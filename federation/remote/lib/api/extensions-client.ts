/**
 * TEMPORARY stand-in for the SDK's `ExtensionsApi`: `@zerpto/sdk` was generated before the spec
 * had `/v1/iam/extensions` and `/v1/iam/menu`. Once the SDK is regenerated, delete this file and
 * import `ExtensionsApi`, `Extension`, `Menu`… from `@zerpto/sdk` instead; names follow the
 * generator's (camelCase, one `…Api` class per tag).
 *
 * Both classes extend the SDK runtime's `BaseAPI`. `ExtensionsApi` holds the operations of a
 * signed-in user and gets the app's configuration, auth middleware included. `ExtensionRegistryApi`
 * holds the platform operator's registration, which must get a configuration without that
 * middleware (see `sdk.ts`).
 * PLATFORM_KEY disabled for now: registration doesn't send the operator's key yet.
 */
import { BaseAPI } from "@zerpto/sdk";

export type LocalizedText = { en: string; id: string };

export type MenuItem = {
  key: string;
  group: string | null;
  order: number;
  icon: string;
  label: LocalizedText;
  route: string;
  permission: string | null;
  badge?: string | null;
  createRoute?: string | null;
};

export type MenuGroup = {
  key: string;
  order: number;
  label: LocalizedText;
  items: MenuItem[];
};

export type Menu = { items: MenuItem[]; groups: MenuGroup[] };

/** One entry of the tenant settings menu. */
export type SettingsMenuItem = {
  key: string;
  /** `null` outside any group. */
  group: string | null;
  order: number;
  icon: string;
  label: LocalizedText;
  route: string;
  permission: string | null;
};

export type ManifestPermission = {
  key: string;
  kind: "read" | "write";
  minimumPlan: "free" | "paid";
  description: string;
};

export type ExtensionFrontend = {
  mode: "module-federation";
  /** URL of the remote's `mf-manifest.json`. */
  remote: string;
  /** The exposed module, `./Routes`. */
  expose: string;
  /** Shared libraries and the version range the extension accepts for each. */
  shared: Record<string, string>;
  menu: MenuItem[];
  settingsMenu: SettingsMenuItem[];
};

export type ExtensionManifest = {
  key: string;
  name: string;
  description: string;
  version: string;
  coreApi: string;
  requires: { services: string[]; grpc: string[]; topics: string[]; permissions: string[] };
  backend: { publishes: string[]; permissions: ManifestPermission[] };
  frontend?: ExtensionFrontend | null;
};

export type Extension = {
  id: string;
  key: string;
  /** `@{tenant}/{key}`, such as `@zerpto/order`. */
  fullKey: string;
  name: string;
  description: string;
  version: string;
  party: string;
  core: boolean;
  status: "pending_review" | "approved" | "rejected";
  /** Whether the signed-in user's tenant uses it. */
  enabled: boolean | null;
  owner: { id: string; key: string; name: string };
  /** The approved manifest, which is live. */
  manifest: ExtensionManifest | null;
  /** Waiting for review. This and the next two are `null` outside the owner tenant. */
  pendingManifest: ExtensionManifest | null;
  manifestUrl: string | null;
  rejectionReason: string | null;
};

type Pagination = { page: number; perPage: number; totalItems: number; totalPages: number };

type WireMenuItem = Omit<MenuItem, "createRoute"> & { create_route?: string | null };
type WireMenu = {
  items: WireMenuItem[];
  groups: (Omit<MenuGroup, "items"> & { items: WireMenuItem[] })[];
};
type WireManifest = Omit<ExtensionManifest, "coreApi" | "backend" | "frontend"> & {
  core_api: string;
  backend: {
    publishes: string[];
    permissions: (Omit<ManifestPermission, "minimumPlan"> & { minimum_plan: "free" | "paid" })[];
  };
  frontend?:
    | (Omit<ExtensionFrontend, "menu" | "settingsMenu"> & {
        menu?: WireMenuItem[];
        settings_menu?: SettingsMenuItem[];
      })
    | null;
};
type WireExtension = Omit<
  Extension,
  "fullKey" | "manifest" | "pendingManifest" | "manifestUrl" | "rejectionReason"
> & {
  full_key: string;
  manifest: WireManifest | null;
  pending_manifest: WireManifest | null;
  manifest_url: string | null;
  rejection_reason: string | null;
};
type WirePagination = { page: number; per_page: number; total_items: number; total_pages: number };

function menuItem({ create_route, ...item }: WireMenuItem): MenuItem {
  return { ...item, createRoute: create_route };
}

/**
 * A manifest writes its own keys short. They are qualified here as the menu and the permission
 * catalogue send them: `{tenant}.{extension}.…`.
 */
function qualify(manifest: ExtensionManifest, fullKey: string): ExtensionManifest {
  const prefix = fullKey.slice(1).replace("/", ".");
  const permission = (key: string) => (key.split(".").length === 2 ? `${prefix}.${key}` : key);
  const entry = <T extends { key: string; permission: string | null }>(item: T): T => ({
    ...item,
    key: `${prefix}.${item.key}`,
    permission: item.permission && permission(item.permission),
  });
  const { backend, frontend } = manifest;
  return {
    ...manifest,
    backend: {
      ...backend,
      permissions: backend.permissions.map((item) => ({ ...item, key: permission(item.key) })),
    },
    frontend: frontend && {
      ...frontend,
      menu: frontend.menu.map(entry),
      settingsMenu: frontend.settingsMenu.map(entry),
    },
  };
}

function manifestOf(wire: WireManifest, fullKey: string): ExtensionManifest {
  const { core_api, backend, frontend, ...other } = wire;
  return qualify(
    {
      ...other,
      coreApi: core_api,
      backend: {
        publishes: backend.publishes,
        permissions: backend.permissions.map(({ minimum_plan, ...permission }) => ({
          ...permission,
          minimumPlan: minimum_plan,
        })),
      },
      frontend: frontend && {
        ...frontend,
        menu: (frontend.menu ?? []).map(menuItem),
        settingsMenu: frontend.settings_menu ?? [],
      },
    },
    fullKey,
  );
}

function extension({
  full_key: fullKey,
  manifest,
  pending_manifest,
  manifest_url,
  rejection_reason,
  ...wire
}: WireExtension): Extension {
  return {
    ...wire,
    fullKey,
    manifest: manifest && manifestOf(manifest, fullKey),
    pendingManifest: pending_manifest && manifestOf(pending_manifest, fullKey),
    manifestUrl: manifest_url,
    rejectionReason: rejection_reason,
  };
}

export class ExtensionsApi extends BaseAPI {
  private async send<T>(path: string, init?: RequestInit, method: "GET" | "POST" = "GET") {
    const response = await this.request({ path, method, headers: {} }, init);
    return (await response.json()) as T;
  }

  /** GET /v1/iam/extensions */
  async listExtensions(
    { page, perPage }: { page?: number; perPage?: number } = {},
    init?: RequestInit,
  ): Promise<{ data: Extension[]; meta: { pagination: Pagination } }> {
    const response = await this.request(
      {
        path: "/v1/iam/extensions",
        method: "GET",
        headers: {},
        query: { ...(page && { page }), ...(perPage && { per_page: perPage }) },
      },
      init,
    );
    const body = (await response.json()) as {
      data: WireExtension[];
      meta: { pagination: WirePagination };
    };
    const { per_page, total_items, total_pages, page: current } = body.meta.pagination;
    return {
      data: body.data.map(extension),
      meta: {
        pagination: {
          page: current,
          perPage: per_page,
          totalItems: total_items,
          totalPages: total_pages,
        },
      },
    };
  }

  /** GET /v1/iam/extensions/{id} */
  async getExtension({ id }: { id: string }) {
    const body = await this.send<{ data: WireExtension; meta: object }>(
      `/v1/iam/extensions/${encodeURIComponent(id)}`,
    );
    return { data: extension(body.data), meta: body.meta };
  }

  /** POST /v1/iam/extensions/{id}/enable */
  async enableExtension({ id }: { id: string }) {
    const body = await this.send<{ data: WireExtension; meta: { also_enabled: string[] } }>(
      `/v1/iam/extensions/${encodeURIComponent(id)}/enable`,
      undefined,
      "POST",
    );
    return { data: extension(body.data), meta: { alsoEnabled: body.meta.also_enabled } };
  }

  /** POST /v1/iam/extensions/{id}/disable */
  async disableExtension({ id }: { id: string }) {
    const body = await this.send<{ data: WireExtension; meta: object }>(
      `/v1/iam/extensions/${encodeURIComponent(id)}/disable`,
      undefined,
      "POST",
    );
    return { data: extension(body.data), meta: body.meta };
  }

  /** POST /v1/iam/extensions/{id}/approve */
  async approveExtension({ id }: { id: string }) {
    const body = await this.send<{ data: WireExtension; meta: object }>(
      `/v1/iam/extensions/${encodeURIComponent(id)}/approve`,
      undefined,
      "POST",
    );
    return { data: extension(body.data), meta: body.meta };
  }

  /** POST /v1/iam/extensions/{id}/reject */
  async rejectExtension({ id, reason }: { id: string; reason: string }) {
    const response = await this.request({
      path: `/v1/iam/extensions/${encodeURIComponent(id)}/reject`,
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: { reason },
    });
    const body = (await response.json()) as { data: WireExtension; meta: object };
    return { data: extension(body.data), meta: body.meta };
  }

  /** POST /v1/iam/extensions/{id}/refresh */
  async refreshExtension({ id }: { id: string }) {
    const body = await this.send<{ data: WireExtension; meta: object }>(
      `/v1/iam/extensions/${encodeURIComponent(id)}/refresh`,
      undefined,
      "POST",
    );
    return { data: extension(body.data), meta: body.meta };
  }

  /** GET /v1/iam/tenant: only its `key`, which the SDK's `Tenant` doesn't have yet. */
  async getTenantKey() {
    const body = await this.send<{ data: { key: string }; meta: object }>("/v1/iam/tenant");
    return { data: body.data.key, meta: body.meta };
  }

  /** GET /v1/iam/menu */
  async getMenu() {
    const body = await this.send<{ data: WireMenu; meta: object }>("/v1/iam/menu");
    return {
      data: {
        items: body.data.items.map(menuItem),
        groups: body.data.groups.map((group) => ({ ...group, items: group.items.map(menuItem) })),
      } satisfies Menu,
      meta: body.meta,
    };
  }
}

export class ExtensionRegistryApi extends BaseAPI {
  /**
   * POST /v1/iam/extensions. A redirect fails the call.
   *
   * PLATFORM_KEY disabled for now: the platform operator's key goes into this one request's header only. It
   * isn't stored, and failing on a redirect keeps it from being passed on.
   */
  async registerExtension({
    // PLATFORM_KEY disabled for now
    // platformKey,
    extensionInput,
  }: {
    // PLATFORM_KEY disabled for now
    // platformKey: string;
    extensionInput: { manifestUrl: string };
  }) {
    const response = await this.request(
      {
        path: "/v1/iam/extensions",
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          // PLATFORM_KEY disabled for now
          // "X-Platform-Key": platformKey,
        },
        body: { manifest_url: extensionInput.manifestUrl },
      },
      { redirect: "error" },
    );
    const body = (await response.json()) as { data: WireExtension; meta: object };
    return { data: extension(body.data), meta: body.meta };
  }
}

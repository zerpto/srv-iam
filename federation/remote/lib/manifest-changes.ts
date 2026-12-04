/** What a manifest waiting for review changes in the live one. */
import type { ExtensionManifest } from "@/lib/api/extensions-client";

export type ChangeArea =
  "version" | "dependencies" | "requiredPermissions" | "permissions" | "events" | "menu" | "app";

export type ManifestChange = {
  area: ChangeArea;
  kind: "added" | "removed" | "changed";
  /** What changed: a key, a requirement or an address. */
  name: string;
};

/** Compares two sets of named items. */
function compare(area: ChangeArea, before: Map<string, string>, after: Map<string, string>) {
  const changes: ManifestChange[] = [];
  for (const [name, value] of after) {
    const old = before.get(name);
    if (old === undefined) changes.push({ area, kind: "added", name });
    else if (old !== value) changes.push({ area, kind: "changed", name });
  }
  for (const name of before.keys()) {
    if (!after.has(name)) changes.push({ area, kind: "removed", name });
  }
  return changes;
}

const names = (list: string[]) => new Map(list.map((name) => [name, name]));

const byKey = (list: { key: string }[]) =>
  new Map(list.map((item) => [item.key, JSON.stringify(item)]));

/** The entries of both menus. */
export const menuEntries = (manifest: ExtensionManifest) => [
  ...(manifest.frontend?.menu ?? []),
  ...(manifest.frontend?.settingsMenu ?? []),
];

/** The app the web app loads, as one value per part. */
function app({ frontend }: ExtensionManifest) {
  const parts = new Map<string, string>();
  if (frontend?.remote) parts.set("remote", frontend.remote);
  if (frontend?.expose) parts.set("expose", frontend.expose);
  if (frontend?.shared) parts.set("shared", JSON.stringify(frontend.shared));
  return parts;
}

export function manifestChanges(live: ExtensionManifest, pending: ExtensionManifest) {
  return [
    ...(live.version === pending.version
      ? []
      : [
          {
            area: "version",
            kind: "changed",
            name: `${live.version} → ${pending.version}`,
          } satisfies ManifestChange,
        ]),
    ...compare("dependencies", names(live.requires.services), names(pending.requires.services)),
    ...compare(
      "requiredPermissions",
      names(live.requires.permissions),
      names(pending.requires.permissions),
    ),
    ...compare("permissions", byKey(live.backend.permissions), byKey(pending.backend.permissions)),
    ...compare("events", names(live.backend.publishes), names(pending.backend.publishes)),
    ...compare("menu", byKey(menuEntries(live)), byKey(menuEntries(pending))),
    ...compare("app", app(live), app(pending)),
  ];
}

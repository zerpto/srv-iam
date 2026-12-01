/**
 * Who may publish and review extensions: only a user of the platform tenant with the permission.
 * For showing and hiding controls; the API enforces access.
 */
import { useApiQuery } from "@/lib/api/query";
import { sdk } from "@/lib/api/sdk";
import { useHost } from "@/shims/host";

/** The key of the tenant that publishes extensions. */
const PLATFORM_TENANT = "zerpto";

export function useExtensionRights() {
  const { permissions } = useHost();
  // A request object of its own, so it doesn't share a cache entry with the workspace page.
  const tenant = useApiQuery("/v1/iam/tenant", { only: "key" }, () =>
    sdk.extensions.getTenantKey(),
  );
  const tenantKey = tenant.data;
  const platform = tenantKey === PLATFORM_TENANT;
  return {
    tenantKey,
    canPublish: platform && permissions.includes("zerpto.iam.extensions.publish"),
    canReview: platform && permissions.includes("zerpto.iam.extensions.review"),
  };
}

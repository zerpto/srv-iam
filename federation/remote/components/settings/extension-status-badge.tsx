"use client";

import { useTranslations } from "next-intl";
import { Badge } from "@/components/ui/badge";
import type { Extension } from "@/lib/extensions";

/**
 * Always on (core), enabled or disabled for this workspace, or where an extension that was never
 * approved stands. An approved one with a newer manifest waiting gets a second badge.
 */
export function ExtensionStatusBadge({ extension }: { extension: Extension }) {
  const t = useTranslations("extensions");
  if (extension.core) return <Badge tone="brand">{t("alwaysOn")}</Badge>;
  if (extension.status !== "approved") {
    return (
      <Badge tone={extension.status === "rejected" ? "warning" : "neutral"}>
        {t(`register.statuses.${extension.status}`)}
      </Badge>
    );
  }
  return (
    <span className="flex flex-wrap justify-end gap-1.5">
      {extension.pendingManifest && <Badge>{t("updateWaiting")}</Badge>}
      <Badge tone={extension.enabled ? "success" : "neutral"}>
        {extension.enabled ? t("enabled") : t("disabled")}
      </Badge>
    </span>
  );
}

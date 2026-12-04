"use client";

import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { detailStyles, Section } from "@/components/ui/detail";
import { invalidateResource } from "@/lib/api/invalidate";
import { approveExtension } from "@/lib/api/platform-api";
import { useApiErrorMessage } from "@/lib/api/use-error-message";
import type { Extension } from "@/lib/extensions";
import { manifestChanges } from "@/lib/manifest-changes";
import { RejectExtensionDialog } from "./reject-extension-dialog";

const TONES = { added: "success", removed: "warning", changed: "neutral" } as const;

/**
 * The manifest waiting for review: what it changes, and for a reviewer the Approve and Reject
 * actions.
 */
export function ExtensionReview({
  extension,
  canReview,
}: {
  extension: Extension;
  canReview: boolean;
}) {
  const t = useTranslations("extensions.review");
  const errorMessage = useApiErrorMessage();
  const queryClient = useQueryClient();
  const [approving, setApproving] = useState(false);
  const [rejecting, setRejecting] = useState(false);
  const { manifest, pendingManifest: pending } = extension;
  if (!pending) return null;
  const changes = manifest ? manifestChanges(manifest, pending) : [];

  async function approve() {
    const result = await approveExtension(extension.id);
    if (result.ok) toast.success(t("approvedToast", { name: extension.name }));
    // The API's message says which rule refused it, such as a dependency.
    else toast.error(result.message || errorMessage(result));
    // A new live manifest changes the permissions and menus too.
    await invalidateResource(
      queryClient,
      "/v1/iam/extensions",
      "/v1/auth/me",
      "/v1/iam/permissions",
      "/v1/iam/menu",
    );
    // Close after a conflict too: retrying can't succeed until something changes.
    return result.ok || result.status === 409;
  }

  return (
    <Section
      title={t("title")}
      subtitle={t(manifest ? "updateHint" : "newHint", { version: pending.version })}
    >
      {manifest && (
        <ul className="divide-y divide-zinc-200 dark:divide-white/10">
          {changes.map((change) => (
            <li
              key={`${change.area} ${change.kind} ${change.name}`}
              className={`${detailStyles.row} flex flex-wrap items-center gap-3 text-sm`}
            >
              <Badge tone={TONES[change.kind]}>{t(`kinds.${change.kind}`)}</Badge>
              <span className="text-zinc-600 dark:text-zinc-400">{t(`areas.${change.area}`)}</span>
              <span className="font-mono break-all text-zinc-900 dark:text-white">
                {change.name}
              </span>
            </li>
          ))}
          {changes.length === 0 && (
            <li className={`${detailStyles.row} text-sm text-zinc-500 dark:text-zinc-400`}>
              {t("otherChanges")}
            </li>
          )}
        </ul>
      )}
      {canReview && (
        <div className="flex flex-wrap gap-2 py-3 pr-(--gutter) pl-(--row-start)">
          <Button onClick={() => setApproving(true)}>{t("approve")}</Button>
          <Button variant="secondary" onClick={() => setRejecting(true)}>
            {t("reject")}
          </Button>
        </div>
      )}

      <ConfirmDialog
        open={approving}
        onClose={() => setApproving(false)}
        title={t("approveTitle", { name: extension.name })}
        description={t(manifest ? "approveUpdateBody" : "approveNewBody")}
        confirmLabel={t("approve")}
        onConfirm={approve}
      />
      <RejectExtensionDialog
        extension={extension}
        open={rejecting}
        onClose={() => setRejecting(false)}
      />
    </Section>
  );
}

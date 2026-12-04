"use client";

import { ArrowPathIcon } from "@heroicons/react/24/outline";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { invalidateResource } from "@/lib/api/invalidate";
import { refreshExtension } from "@/lib/api/platform-api";
import { useApiErrorMessage } from "@/lib/api/use-error-message";
import type { Extension } from "@/lib/extensions";

/** POST /v1/iam/extensions/{id}/refresh: fetches the manifest again, to be reviewed. */
export function RefreshExtensionButton({ extension }: { extension: Extension }) {
  const t = useTranslations("extensions.review");
  const errorMessage = useApiErrorMessage();
  const queryClient = useQueryClient();
  const [pending, setPending] = useState(false);

  async function refresh() {
    setPending(true);
    const result = await refreshExtension(extension.id);
    if (result.ok) {
      await invalidateResource(queryClient, "/v1/iam/extensions");
      toast.success(t(result.data.pendingManifest ? "refreshedToast" : "unchangedToast"));
    } else {
      // The API's message says what is wrong with the manifest or its address.
      toast.error(result.message || errorMessage(result));
    }
    setPending(false);
  }

  return (
    <Button variant="secondary" loading={pending} onClick={() => void refresh()}>
      <ArrowPathIcon aria-hidden="true" className="size-5" />
      {t("refresh")}
    </Button>
  );
}

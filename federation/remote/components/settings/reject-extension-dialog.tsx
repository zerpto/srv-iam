"use client";

import { zodResolver } from "@hookform/resolvers/zod";
import { XCircleIcon } from "@heroicons/react/24/outline";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useMemo, useState } from "react";
import { useForm } from "react-hook-form";
import { toast } from "sonner";
import { Alert } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Dialog, DialogActions } from "@/components/ui/dialog";
import { TextAreaField } from "@/components/ui/textarea-field";
import { invalidateResource } from "@/lib/api/invalidate";
import { rejectExtension } from "@/lib/api/platform-api";
import { useApiErrorMessage } from "@/lib/api/use-error-message";
import type { Extension } from "@/lib/extensions";
import { applyActionError } from "@/lib/forms";
import {
  createRejectExtensionSchema,
  type RejectExtensionValues,
} from "@/lib/validations/platform";

const EMPTY: RejectExtensionValues = { reason: "" };

/** POST /v1/iam/extensions/{id}/reject: refuses the waiting manifest and says why. */
export function RejectExtensionDialog({
  extension,
  open,
  onClose,
}: {
  extension: Extension;
  open: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("extensions.review");
  const tc = useTranslations("common");
  const tv = useTranslations("validation");
  const errorMessage = useApiErrorMessage();
  const queryClient = useQueryClient();
  const [formError, setFormError] = useState<string | null>(null);
  const schema = useMemo(() => createRejectExtensionSchema(tv), [tv]);
  const {
    register,
    handleSubmit,
    setError,
    reset,
    formState: { errors, isSubmitting },
  } = useForm<RejectExtensionValues>({ resolver: zodResolver(schema), defaultValues: EMPTY });

  function close() {
    if (isSubmitting) return;
    reset(EMPTY);
    setFormError(null);
    onClose();
  }

  async function onSubmit({ reason }: RejectExtensionValues) {
    setFormError(null);
    const result = await rejectExtension(extension.id, reason);
    if (!result.ok) {
      // Someone else decided in the meantime: show what the extension looks like now.
      if (result.status === 409) await invalidateResource(queryClient, "/v1/iam/extensions");
      setFormError(
        applyActionError(result, result.message || errorMessage(result), setError, {
          reason: "reason",
        }),
      );
      return;
    }
    await invalidateResource(queryClient, "/v1/iam/extensions");
    toast.success(t("rejectedToast", { name: extension.name }));
    reset(EMPTY);
    onClose();
  }

  return (
    <Dialog
      open={open}
      onClose={close}
      title={t("rejectTitle", { name: extension.name })}
      description={t("rejectBody")}
      icon={XCircleIcon}
      tone="danger"
    >
      <form noValidate method="post" onSubmit={handleSubmit(onSubmit)} className="space-y-3">
        {formError && <Alert>{formError}</Alert>}
        <TextAreaField
          label={t("reason")}
          hint={t("reasonHint")}
          rows={4}
          autoFocus
          error={errors.reason?.message}
          {...register("reason")}
        />
        <DialogActions>
          <Button variant="secondary" onClick={close} disabled={isSubmitting}>
            {tc("cancel")}
          </Button>
          <Button type="submit" variant="danger" loading={isSubmitting}>
            {t("reject")}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

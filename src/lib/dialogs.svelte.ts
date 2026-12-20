// In-app dialogs with the same call shape as `ask` and `message` of
// @tauri-apps/plugin-dialog, drawn by Dialog.svelte in the app's style.

export type DialogKind = "info" | "warning" | "error";

export interface DialogOptions {
  title?: string;
  kind?: DialogKind;
  /** Label of the confirm button. */
  okLabel?: string;
  /** Label of the cancel button. */
  cancelLabel?: string;
  /** Red confirm button for destructive actions; focus starts on cancel. */
  danger?: boolean;
}

export interface DialogRequest extends DialogOptions {
  message: string;
  /** `ask` has a cancel button, `message` does not. */
  confirm: boolean;
  resolve: (ok: boolean) => void;
}

/** Dialogs wait in line: the first one is on screen. */
export const dialogs = $state<{ queue: DialogRequest[] }>({ queue: [] });

function open(message: string, confirm: boolean, options: DialogOptions = {}) {
  return new Promise<boolean>((resolve) => {
    dialogs.queue.push({ ...options, message, confirm, resolve });
  });
}

export const ask = (message: string, options?: DialogOptions) =>
  open(message, true, options);

export const message = async (text: string, options?: DialogOptions) => {
  await open(text, false, options);
};

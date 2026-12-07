export async function copyText(text: string): Promise<void> {
  if (!navigator.clipboard?.writeText) {
    copyWithTextarea(text);
    return;
  }
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    copyWithTextarea(text);
  }
}

function copyWithTextarea(text: string) {
  const previousFocus = document.activeElement;
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.readOnly = true;
  textarea.style.cssText = "position:fixed;left:0;top:0;opacity:0;pointer-events:none";
  (previousFocus?.closest('[role="dialog"],dialog') ?? document.body).appendChild(textarea);
  try {
    textarea.focus({ preventScroll: true });
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    if (!document.execCommand?.("copy")) {
      throw new Error("Clipboard unavailable.");
    }
  } finally {
    textarea.remove();
    if (previousFocus instanceof HTMLElement) {
      previousFocus.focus({ preventScroll: true });
    }
  }
}

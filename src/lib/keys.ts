// Punctuation is matched by Windows virtual key code, as VS Code does.
// On an Italian keyboard, for example, "Ctrl+/" is the key labelled "ù".
const punctuation: Record<number, string> = {
  186: ";",
  187: "=",
  188: ",",
  189: "-",
  190: ".",
  191: "/",
  192: "`",
  219: "[",
  220: "\\",
  221: "]",
  222: "'",
};

/**
 * Returns a name such as "ctrl+shift+s" for a key event.
 * Returns "" for a lone modifier and for AltGr, which types characters.
 */
export function chord(event: KeyboardEvent): string {
  if (["Control", "Shift", "Alt", "AltGraph", "Meta"].includes(event.key)) return "";
  if (event.getModifierState("AltGraph")) return "";
  let key: string;
  if (/^[a-z]$/i.test(event.key)) key = event.key.toLowerCase();
  else if (/^(Digit\d|Numpad)/.test(event.code) && event.ctrlKey) {
    key = event.code.replace("Digit", "").toLowerCase();
  } else key = punctuation[event.keyCode] ?? event.key.toLowerCase();
  return (
    (event.ctrlKey ? "ctrl+" : "") +
    (event.shiftKey ? "shift+" : "") +
    (event.altKey ? "alt+" : "") +
    key
  );
}

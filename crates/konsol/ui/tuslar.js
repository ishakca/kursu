// KeyboardEvent.code → PS/2 set 1 tarama kodu. Fiziksel tuş gönderilir; harfi öğrenci
// bilgisayarının klavye düzeni belirler. Üst bayt 0xE0: genişletilmiş tuş.
const sirali = (bas, kodlar) => kodlar.split(" ").map((k, i) => [k, bas + i]);
export const TUSLAR = new Map([
  ["Escape", 0x01],
  ...sirali(0x02, "Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Minus Equal Backspace Tab"),
  ...sirali(0x10, "KeyQ KeyW KeyE KeyR KeyT KeyY KeyU KeyI KeyO KeyP BracketLeft BracketRight Enter ControlLeft"),
  ...sirali(0x1e, "KeyA KeyS KeyD KeyF KeyG KeyH KeyJ KeyK KeyL Semicolon Quote Backquote ShiftLeft Backslash"),
  ...sirali(0x2c, "KeyZ KeyX KeyC KeyV KeyB KeyN KeyM Comma Period Slash ShiftRight NumpadMultiply AltLeft Space CapsLock"),
  ...sirali(0x3b, "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10"),
  ["ScrollLock", 0x46],
  ...sirali(0x47, "Numpad7 Numpad8 Numpad9 NumpadSubtract Numpad4 Numpad5 Numpad6 NumpadAdd Numpad1 Numpad2 Numpad3 Numpad0 NumpadDecimal"),
  ["IntlBackslash", 0x56], ["F11", 0x57], ["F12", 0x58],
  ["NumpadEnter", 0xe01c], ["ControlRight", 0xe01d], ["NumpadDivide", 0xe035], ["PrintScreen", 0xe037], ["AltRight", 0xe038], ["NumLock", 0x45],
  ["Home", 0xe047], ["ArrowUp", 0xe048], ["PageUp", 0xe049], ["ArrowLeft", 0xe04b], ["ArrowRight", 0xe04d], ["End", 0xe04f],
  ["ArrowDown", 0xe050], ["PageDown", 0xe051], ["Insert", 0xe052], ["Delete", 0xe053], ["MetaLeft", 0xe05b], ["MetaRight", 0xe05c], ["ContextMenu", 0xe05d],
]);

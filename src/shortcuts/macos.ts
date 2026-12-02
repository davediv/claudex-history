// macOS's own keyboard shortcuts, by what they do: those the system takes
// before any app hears them, and the standard commands of every Mac app's
// menus (the app, File, Edit, View, Window and Help menus), as Apple's "Mac
// keyboard shortcuts" and the Human Interface Guidelines list them. An app's
// shortcut may use one only to do what it does in every app (D-88). Text
// formatting (bold, links) is left out: the app edits no documents.
//
// Keys are written as the shortcut registry writes them.

export const MACOS_SHORTCUTS: Readonly<Record<string, string>> = {
  // Taken by the system.
  "Meta+Space": "Spotlight",
  "Alt+Meta+Space": "Finder search window",
  "Control+Space": "Previous input source",
  "Control+Alt+Space": "Next input source",
  "Control+Meta+Space": "Character Viewer",
  "Meta+Tab": "Switch apps",
  "Shift+Meta+Tab": "Switch apps backwards",
  "Meta+`": "Switch windows of the app",
  "Alt+Meta+Escape": "Force Quit",
  "Control+Meta+Q": "Lock Screen",
  "Shift+Meta+Q": "Log Out",
  "Alt+Shift+Meta+Q": "Log Out at once",
  "Shift+Meta+3": "Screenshot",
  "Shift+Meta+4": "Screenshot of a part",
  "Shift+Meta+5": "Screenshot and recording",
  "Alt+Meta+D": "Show or hide the Dock",
  "Control+ArrowUp": "Mission Control",
  "Control+ArrowDown": "App windows",
  "Control+ArrowLeft": "Move a space left",
  "Control+ArrowRight": "Move a space right",
  "Control+Meta+D": "Look Up",
  "Meta+H": "Hide",
  "Alt+Meta+H": "Hide others",
  "Meta+M": "Minimize",
  "Alt+Meta+M": "Minimize all",
  "Meta+Q": "Quit",

  // The app menu.
  "Meta+,": "Settings",

  // The File menu.
  "Meta+N": "New",
  "Shift+Meta+N": "New folder",
  "Meta+O": "Open",
  "Meta+W": "Close",
  "Alt+Meta+W": "Close all",
  "Meta+S": "Save",
  "Shift+Meta+S": "Duplicate",
  "Alt+Shift+Meta+S": "Save as",
  "Meta+P": "Print",
  "Shift+Meta+P": "Page Setup",
  "Meta+T": "New tab",

  // The Edit menu.
  "Meta+Z": "Undo",
  "Shift+Meta+Z": "Redo",
  "Meta+X": "Cut",
  "Meta+C": "Copy",
  "Meta+V": "Paste",
  "Alt+Shift+Meta+V": "Paste and match style",
  "Meta+A": "Select all",
  "Meta+F": "Find",
  "Meta+G": "Find next",
  "Shift+Meta+G": "Find previous",
  "Meta+E": "Use selection for Find",
  "Meta+J": "Jump to selection",
  "Meta+;": "Check spelling",
  "Meta+:": "Spelling and Grammar",
  "Control+Meta+E": "Emoji and Symbols",

  // The View menu.
  "Control+Meta+F": "Full Screen",
  "Control+Meta+S": "Show or hide the sidebar",
  "Alt+Meta+T": "Show or hide the toolbar",
  "Meta++": "Zoom in",
  "Meta+=": "Zoom in",
  "Meta+-": "Zoom out",
  "Meta+0": "Actual size",

  // The Window and Help menus.
  "Shift+Meta+\\": "Show all tabs",
  "Shift+Meta+?": "Help",
};

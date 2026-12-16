// What platform the app runs on, and the names of things that differ between them.
// The webview's user agent says it: WebKit on macOS ("Macintosh"), WebView2 on Windows
// ("Windows NT").

const ua = typeof navigator === 'undefined' ? '' : navigator.userAgent;

export const isMac = /Macintosh|Mac OS X/.test(ua);
export const isWindows = /Windows/.test(ua);

/** The settings key with this platform's shortcut changes (each device keeps both). */
export const SHORTCUTS_KEY: 'shortcuts' | 'shortcuts_windows' = isMac ? 'shortcuts' : 'shortcuts_windows';

/** The system password store. */
export const KEYCHAIN = isWindows ? 'Windows Credential Manager' : 'Keychain';
/** The file manager, for "Show in …". */
export const FILE_MANAGER = isWindows ? 'File Explorer' : 'Finder';
/** This computer, in sentences ("on this Mac"). */
export const THIS_DEVICE = isMac ? 'this Mac' : 'this PC';
/** Your computers, in sentences ("all your Macs"). */
export const YOUR_DEVICES = isMac ? 'your Macs' : 'your computers';
/** The other ones ("each of your other Macs"). */
export const OTHER_DEVICE = isMac ? 'another Mac' : 'another computer';

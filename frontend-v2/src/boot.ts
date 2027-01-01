/** What the server stamps into the page before any script runs (app/webui.py). */
export interface Boot {
  /** URL prefix of the whole app: Home Assistant's path or a proxy's; "" otherwise. */
  base: string;
  /** Where this page lives: `base`, plus "/next" while the classic page owns the root. */
  page: string;
  /** Opened through Home Assistant, which signs its user in. */
  homeAssistant: boolean;
  /** The browser's address follows the page (Settings > Appearance). */
  addresses: boolean;
  /** This computer's own number, date and clock formats. */
  formats: Record<string, unknown>;
}

declare global {
  interface Window {
    KL_BOOT?: Partial<Boot>;
    /** Present in the web demo, where the backend runs inside the page. */
    KL_WEB_DEMO?: unknown;
  }
}

export const boot: Readonly<Boot> = {
  base: "",
  page: "",
  homeAssistant: false,
  addresses: true,
  formats: {},
  ...window.KL_BOOT,
};

export const isWebDemo = window.KL_WEB_DEMO !== undefined;

/** A developer's own copy, with add-ons in its page. */
export const isDeveloperCopy = (): boolean => "__KL_DEVNOTES" in window;

interface DesktopApp {
  webview?: { getCurrentWebview: () => { label: string; setZoom: (level: number) => Promise<void> } };
  dialog?: { open: (options: { directory: boolean; defaultPath?: string | undefined }) => Promise<string | null> };
}

/** What the desktop app's own window offers; undefined in a browser. */
export const desktopApp = (window as { ["__TAURI__"]?: DesktopApp })["__TAURI__"];
export const inDesktopApp = desktopApp !== undefined;

/** An app path ("/login") as the browser must request it. */
export const appUrl = (path: string): string => boot.base + path;

/** The open page as an app path, without the prefix a proxy adds. */
export const currentPath = (): string =>
  (location.pathname.startsWith(boot.base) ? location.pathname.slice(boot.base.length) : location.pathname) + location.search;

import type { WebViewBridge } from './types';

/** The WebView2 host bridge, absent when the page is opened in a plain browser preview. */
export const webview: WebViewBridge | null =
  (window.chrome && window.chrome.webview) || null;

/** Posts one message to the native host, if there is one. */
export function send(message: unknown): void {
  if (webview) webview.postMessage(message);
}

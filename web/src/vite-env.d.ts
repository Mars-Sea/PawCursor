/// <reference types="vite/client" />

declare const __APP_VERSION__: string;

interface ImportMetaEnv {
  readonly VITE_APP_VERSION?: string;
  readonly VITE_DOWNLOAD_PROXY_PREFIX?: string;
  readonly VITE_DOWNLOAD_PROXY_FALLBACK_PREFIX?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}

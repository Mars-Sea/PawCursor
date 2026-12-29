import fs from 'node:fs';
import path from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';

function readAppVersion(): string {
  const envVersion = process.env.VITE_APP_VERSION?.trim();
  if (envVersion) return envVersion.replace(/^v/i, '');
  try {
    const cargoToml = fs.readFileSync(path.resolve(__dirname, '../Cargo.toml'), 'utf8');
    const match = cargoToml.match(/^version\s*=\s*"([^"]+)"/m);
    if (match?.[1]) return match[1].trim();
  } catch {
    // Fall back to web/package.json when Cargo.toml is outside the build root.
  }
  try {
    const pkg = JSON.parse(fs.readFileSync(path.resolve(__dirname, 'package.json'), 'utf8')) as {
      appVersion?: string;
      version?: string;
    };
    if (pkg.appVersion) return pkg.appVersion.replace(/^v/i, '');
    if (pkg.version) return pkg.version.replace(/^v/i, '');
  } catch {
    // Ignore and use static fallback.
  }
  return '0.3.2';
}

export default defineConfig({
  plugins: [react(), tailwindcss()],
  define: {
    __APP_VERSION__: JSON.stringify(readAppVersion()),
  },
  server: {
    port: 5173,
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
    },
  },
  build: {
    target: 'es2022',
    sourcemap: false,
  },
});

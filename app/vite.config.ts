/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Plugin } from 'vite';
import { hostingUrl } from './src/lib/hosting-url';
import { previewBuild } from './src/lib/preview-flag';

// Label reading on the web (D-74): the OCR models from `models/ocr/` are
// served beside the app as `ocr/*.onnx` and fetched by the worker the first
// time a label is read. Only the web build carries them; Android compiles
// them into the native library instead.
const OCR_MODELS = ['text-detection.onnx', 'text-recognition.onnx'];
function ocrModels(): Plugin {
  const file = (n: string) => resolve(import.meta.dirname, '../models/ocr', n);
  return {
    name: 'housewright-ocr-models',
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const m = /\/ocr\/([a-z-]+\.onnx)$/.exec(req.url ?? '');
        if (!m || !OCR_MODELS.includes(m[1])) return next();
        res.setHeader('Content-Type', 'application/octet-stream');
        res.end(readFileSync(file(m[1])));
      });
    },
    generateBundle() {
      for (const n of OCR_MODELS) {
        this.emitFile({ type: 'asset', fileName: `ocr/${n}`, source: readFileSync(file(n)) });
      }
    },
  };
}

// The web build's Content Security Policy (security review H1): only this
// origin's scripts (plus WebAssembly), no inline script, no plugins, no
// forms or <base> elsewhere. Sync servers are reached over https (or http
// to this computer in development). No inline styles (Svelte sets styles
// through the style object, which this allows), no blob: workers (the
// database worker is a file of this origin), no frames. Framing cannot be
// forbidden from a <meta> policy: the host must send frame-ancestors (see
// docs/security-reviews/2026-11-29-fixes/web-ui.md). Tauri has its own CSP in
// src-tauri/tauri.conf.json, so this is added only to the web build.
const WEB_CSP = [
  "default-src 'self'",
  "script-src 'self' 'wasm-unsafe-eval'",
  "worker-src 'self'",
  "frame-src 'none'",
  // No IPv6 loopback (`[::1]`): a policy's host source cannot be an IPv6
  // literal, so browsers drop it as invalid. `localhost` covers this
  // computer over IPv6 too.
  "connect-src 'self' https: http://localhost:* http://127.0.0.1:*",
  "img-src 'self' data: blob:",
  "style-src 'self'",
  "font-src 'self' data:",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
].join('; ');
function webCsp(): Plugin {
  return {
    name: 'housewright-web-csp',
    transformIndexHtml(html) {
      return html.replace(
        '<meta charset="UTF-8" />',
        `<meta charset="UTF-8" />\n    <meta http-equiv="Content-Security-Policy" content="${WEB_CSP}" />`,
      );
    },
  };
}

// A preview build says so in its page (D-366), so the publishing workflow
// can check it built the right thing before it goes on GitHub Pages.
function previewMarker(): Plugin {
  return {
    name: 'housewright-preview-marker',
    transformIndexHtml(html) {
      return html.replace('<title>', '<meta name="housewright-build" content="preview" />\n    <title>');
    },
  };
}

// Modes: default = Tauri (native core through invoke); `web` = the core as
// WebAssembly in a worker with SQLite on OPFS; `test` = vitest with a fake.
export default defineConfig(({ mode }) => {
  // Preview builds (D-366): HW_PREVIEW=1 or VITE_PREVIEW=1. Tests always
  // see an ordinary build; the preview tests mock lib/preview.ts.
  const preview = mode === 'test' ? false : previewBuild(process.env);
  return {
    plugins: [svelte(), ...(mode === 'web' ? [ocrModels(), webCsp()] : []), ...(preview ? [previewMarker()] : [])],
    define: {
      __HOSTING_URL__: JSON.stringify(hostingUrl(process.env)),
      __PREVIEW__: JSON.stringify(preview),
      __BACKEND__: JSON.stringify(mode === 'web' ? 'wasm' : mode === 'test' ? 'test' : 'tauri'),
    },
    base: './',
    clearScreen: false,
    server: {
      port: 5173,
      strictPort: true,
      host: process.env.TAURI_DEV_HOST || false,
      fs: { allow: ['..'] },
    },
    worker: { format: 'es' },
    build: {
      target: 'es2022',
      outDir: mode === 'web' ? 'dist-web' : 'dist',
      emptyOutDir: true,
    },
    resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined,
    test: {
      environment: 'jsdom',
      include: ['src/**/*.test.ts'],
    },
  };
});

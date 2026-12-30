import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, '..');
const iconDir = path.join(root, 'assets', 'icon');
// Use the transparent 1024px master directly. Quick Look flattens SVG previews onto white.
const master = path.join(iconDir, 'pawcursor.png');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pawcursor-icons-'));

function resizePng(srcPng, size, dstPng) {
  execFileSync('sips', ['-z', String(size), String(size), srcPng, '--out', dstPng], { stdio: 'pipe' });
}

function readPngDimensions(buf) {
  // Standard PNG IHDR width/height at offsets 16..24
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

function buildIco(pngBuffers) {
  const count = pngBuffers.length;
  const headerSize = 6 + count * 16;
  const header = Buffer.alloc(headerSize);
  header.writeUInt16LE(0, 0); // reserved
  header.writeUInt16LE(1, 2); // type = 1 (ICO)
  header.writeUInt16LE(count, 4);

  let offset = headerSize;
  for (let i = 0; i < count; i++) {
    const buf = pngBuffers[i];
    const { width, height } = readPngDimensions(buf);
    const entry = 6 + i * 16;
    header.writeUInt8(width >= 256 ? 0 : width, entry + 0);
    header.writeUInt8(height >= 256 ? 0 : height, entry + 1);
    header.writeUInt8(0, entry + 2); // color palette
    header.writeUInt8(0, entry + 3); // reserved
    header.writeUInt16LE(1, entry + 4); // color planes
    header.writeUInt16LE(32, entry + 6); // bits per pixel
    header.writeUInt32LE(buf.length, entry + 8);
    header.writeUInt32LE(offset, entry + 12);
    offset += buf.length;
  }

  return Buffer.concat([header, ...pngBuffers]);
}

// 1. Build macOS AppIcon.icns via iconutil
const iconsetDir = path.join(tmp, 'AppIcon.iconset');
fs.mkdirSync(iconsetDir, { recursive: true });

const macSizes = [
  ['icon_16x16.png', 16],
  ['icon_16x16@2x.png', 32],
  ['icon_32x32.png', 32],
  ['icon_32x32@2x.png', 64],
  ['icon_128x128.png', 128],
  ['icon_128x128@2x.png', 256],
  ['icon_256x256.png', 256],
  ['icon_256x256@2x.png', 512],
  ['icon_512x512.png', 512],
  ['icon_512x512@2x.png', 1024],
];

for (const [name, size] of macSizes) {
  const dst = path.join(iconsetDir, name);
  if (size === 1024) fs.copyFileSync(master, dst);
  else resizePng(master, size, dst);
}

const icnsOut = path.join(iconDir, 'AppIcon.icns');
execFileSync('iconutil', ['-c', 'icns', iconsetDir, '-o', icnsOut], { stdio: 'inherit' });

// 2. Build Windows multi-resolution app.ico (16..256 PNG-in-ICO)
const winSizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const winPngs = winSizes.map((size) => {
  const dst = path.join(tmp, `win-${size}.png`);
  resizePng(master, size, dst);
  const png = fs.readFileSync(dst);
  if (png[25] !== 6) throw new Error(`Expected RGBA PNG at ${size}px`);
  return png;
});
const icoOut = path.join(iconDir, 'app.ico');
fs.writeFileSync(icoOut, buildIco(winPngs));

// 3. Reuse the 256px Windows frame for Linux.
const linuxPngOut = path.join(iconDir, 'pawcursor-256.png');
fs.writeFileSync(linuxPngOut, winPngs[winSizes.indexOf(256)]);

fs.rmSync(tmp, { recursive: true, force: true });
for (const file of [icnsOut, icoOut, linuxPngOut]) {
  console.log(`Generated ${file} (${fs.statSync(file).size} bytes)`);
}

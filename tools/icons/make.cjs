// Only needed when changing the icon. From the repository root on macOS:
// npm install --prefix target/icon-tools --no-save --ignore-scripts @resvg/resvg-js@2.6.2
// NODE_PATH=target/icon-tools/node_modules node tools/icons/make.cjs
const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');
const { tmpdir } = require('node:os');
const { Resvg } = require('@resvg/resvg-js');

const dir = path.resolve(__dirname, '../../assets/icons');
const svg = fs.readFileSync(path.join(dir, 'cloakframe.svg'));
const rasters = new Map();

function png(size) {
  if (!rasters.has(size)) {
    const renderer = new Resvg(svg, { fitTo: { mode: 'width', value: size } });
    rasters.set(size, renderer.render().asPng());
  }
  return rasters.get(size);
}

function windowsIcon() {
  const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
  const directory = Buffer.alloc(6 + 16 * sizes.length);
  directory.writeUInt16LE(1, 2);
  directory.writeUInt16LE(sizes.length, 4);
  let offset = directory.length;
  for (const [i, size] of sizes.entries()) {
    const start = 6 + i * 16;
    // ICO represents a 256-pixel side by a zero byte.
    directory[start] = directory[start + 1] = size === 256 ? 0 : size;
    directory.writeUInt16LE(1, start + 4);
    directory.writeUInt16LE(32, start + 6);
    directory.writeUInt32LE(png(size).length, start + 8);
    directory.writeUInt32LE(offset, start + 12);
    offset += png(size).length;
  }
  return Buffer.concat([directory, ...sizes.map(png)]);
}

function macIcon() {
  // iconutil reads PNG chunks in the legacy 16/32 slots as raw color planes.
  // Let it choose the right encoding for each size, including the ARGB slots.
  const work = fs.mkdtempSync(path.join(tmpdir(), 'cloakframe-icon-'));
  const set = path.join(work, 'CloakFrame.iconset');
  const output = path.join(work, 'CloakFrame.icns');
  try {
    fs.mkdirSync(set);
    for (const size of [16, 32, 128, 256, 512]) {
      const base = path.join(set, `icon_${size}x${size}`);
      fs.writeFileSync(base + '.png', png(size));
      fs.writeFileSync(base + '@2x.png', png(size * 2));
    }
    execFileSync('/usr/bin/iconutil', ['-c', 'icns', set, '-o', output]);
    return fs.readFileSync(output);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

for (const [name, data] of [
  ['cloakframe.png', png(512)],
  ['cloakframe-512.png', png(512)],
  ['cloakframe.ico', windowsIcon()],
  ['CloakFrame.icns', macIcon()],
]) {
  fs.writeFileSync(path.join(dir, name), data);
}

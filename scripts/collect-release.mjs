// tauri build 후 NSIS 설치 파일을 release/v<버전>/ 으로 복사함
import { readFileSync, readdirSync, mkdirSync, copyFileSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
const conf = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"));
const cargo = readFileSync(join(root, "src-tauri", "Cargo.toml"), "utf8");
const cargoVersion = (cargo.match(/^version\s*=\s*"([^"]+)"/m) || [])[1];

if (conf.version !== version || cargoVersion !== version) {
  console.error(`버전 불일치: package.json=${version}, tauri.conf.json=${conf.version}, Cargo.toml=${cargoVersion}`);
  process.exit(1);
}

const srcDir = join(root, "src-tauri", "target", "release", "bundle", "nsis");
if (!existsSync(srcDir)) {
  console.error(`빌드 결과 폴더 없음: ${srcDir}`);
  process.exit(1);
}
const files = readdirSync(srcDir).filter((f) => f.endsWith(".exe") && f.includes(`_${version}_`));
if (files.length === 0) {
  console.error(`버전 ${version} 설치 파일 없음: ${srcDir}`);
  process.exit(1);
}

const outDir = join(root, "release", `v${version}`);
mkdirSync(outDir, { recursive: true });
for (const f of files) {
  copyFileSync(join(srcDir, f), join(outDir, f));
  console.log(`복사: release/v${version}/${f}`);
}

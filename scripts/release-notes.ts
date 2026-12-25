/** Print one version's CHANGELOG section, for the GitHub release body. */
import { readFileSync } from 'node:fs';

const tag = process.argv[2] ?? '';
const lines = readFileSync('CHANGELOG.md', 'utf8').split('\n');
const start = lines.findIndex((line) => line.startsWith(`## ${tag} `) || line === `## ${tag}`);
if (!tag || start < 0) {
  console.error(`release-notes: CHANGELOG.md has no section for "${tag}"`);
  process.exit(1);
}
const rest = lines.slice(start + 1);
const end = rest.findIndex((line) => line.startsWith('## '));
console.log(
  rest
    .slice(0, end < 0 ? undefined : end)
    .join('\n')
    .trim(),
);
console.log(`
### Install

- **macOS 13+** (Apple silicon and Intel): the \`.dmg\`
- **Windows 10 and 11** (x64): \`-setup.exe\`
- **Linux** (x64): \`.AppImage\`, \`.deb\` or \`.rpm\`

These builds are not notarized by Apple or signed with a Microsoft certificate, so macOS and Windows ask you to confirm the first launch: https://usesift.xyz/download#first-launch. In-app updates are signed with Sift's own key.`);

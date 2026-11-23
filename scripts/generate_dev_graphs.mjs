import { readFileSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { getID } from '../src/website/misc.js';
import { sortMetadata2 } from '../src/website/search.js';

const [metadataPath, generator, measurementsRoot, renderer, jobs, countArgument] = process.argv.slice(2);
const count = Number(countArgument);
if (!metadataPath || !generator || !measurementsRoot || !renderer || !jobs || !Number.isSafeInteger(count) || count < 1) {
    console.error('Expected metadata, generator, measurement root, renderer, jobs, and a positive speaker count.');
    process.exit(1);
}

const metadata = JSON.parse(readFileSync(metadataPath, 'utf8'));
const speakers = new Map(Object.entries(metadata).map(([name, speaker]) => [getID(speaker.brand, speaker.model), { name, speaker }]));
const ordered = sortMetadata2(new Map([...speakers].map(([id, value]) => [id, value.speaker])), { by: 'date', reverse: false });
const selected = ordered.slice(0, count).map((id) => speakers.get(id));
if (!selected.length) {
    throw new Error(`No speakers found in ${metadataPath}`);
}
console.log(`Regenerating graphs for ${selected.length} home-page speakers:`);
for (const { name } of selected) console.log(`  ${name}`);

const temp = mkdtempSync(join(tmpdir(), 'spinorama-dev-graphs-'));
try {
    const selection = join(temp, 'metadata.json');
    writeFileSync(selection, JSON.stringify(Object.fromEntries(selected.map(({ name, speaker }) => [name, speaker]))));
    const result = spawnSync(generator, [
        '--metadata-json', selection,
        '--measurements-root', measurementsRoot,
        '--jobs', jobs,
        '--render-images-bin', renderer,
        '--render-png', '--render-webp', '--force',
    ], { stdio: 'inherit' });
    if (result.error) throw result.error;
    process.exitCode = result.status ?? 1;
} finally {
    rmSync(temp, { recursive: true, force: true });
}

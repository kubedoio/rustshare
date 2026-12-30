import { cp, rm } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

const source = new URL('../node_modules/@excalidraw/excalidraw/dist/prod/fonts/', import.meta.url);
const target = new URL('../static/excalidraw-assets/fonts/', import.meta.url);

await rm(fileURLToPath(target), { recursive: true, force: true });
await cp(fileURLToPath(source), fileURLToPath(target), { recursive: true });

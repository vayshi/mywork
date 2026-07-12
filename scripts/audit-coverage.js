import { readdir, readFile, writeFile, stat } from 'fs/promises';
import { join, relative, extname, dirname } from 'path';

const ROOT = process.cwd();
const FRONTEND_SRC = join(ROOT, 'src');
const RUST_SRC = join(ROOT, 'src-tauri', 'src');
const OUT = join(ROOT, 'docs', 'test-coverage-inventory.md');

async function* walk(dir, predicate) {
  const entries = await readdir(dir, { withFileTypes: true });
  for (const entry of entries) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === 'node_modules' || entry.name === 'dist') continue;
      yield* walk(full, predicate);
    } else if (predicate(full)) {
      yield full;
    }
  }
}

async function countTests(filePath) {
  const content = await readFile(filePath, 'utf-8');
  const itMatches = content.match(/\bit\s*\(/g) || [];
  const testMatches = content.match(/\btest\s*\(/g) || [];
  return itMatches.length + testMatches.length;
}

async function countRustTests(filePath) {
  const content = await readFile(filePath, 'utf-8');
  const fnTests = content.match(/#\[test\]\s*\n\s*fn\s+/g) || [];
  return fnTests.length;
}

async function buildFrontendInventory() {
  const testFiles = [];
  const sourceFiles = [];

  for await (const file of walk(FRONTEND_SRC, (p) => /\.test\.(ts|tsx)$/.test(p))) {
    testFiles.push(relative(ROOT, file));
  }

  for await (const file of walk(FRONTEND_SRC, (p) => {
    const ext = extname(p);
    return (ext === '.ts' || ext === '.tsx') && !p.includes('.test.');
  })) {
    sourceFiles.push(relative(ROOT, file));
  }

  const testedSources = new Set();
  const testEntries = [];
  for (const tf of testFiles) {
    const base = tf.replace(/\.test\.(ts|tsx)$/, '');
    testedSources.add(base);
    const count = await countTests(join(ROOT, tf));
    testEntries.push({ file: tf, count, source: base });
  }

  const untested = sourceFiles
    .filter((sf) => !testedSources.has(sf))
    .sort();

  return { testEntries, untested, totalTests: testEntries.reduce((s, e) => s + e.count, 0) };
}

async function buildRustInventory() {
  const testedModules = [];
  const untestedModules = [];
  let totalTests = 0;

  for await (const file of walk(RUST_SRC, (p) => p.endsWith('.rs'))) {
    const rel = relative(ROOT, file);
    const count = await countRustTests(file);
    totalTests += count;
    if (count > 0) {
      testedModules.push({ file: rel, count });
    } else {
      untestedModules.push(rel);
    }
  }

  return { testedModules, untestedModules, totalTests };
}

function groupByDir(files) {
  const map = {};
  for (const f of files) {
    const dir = dirname(f);
    if (!map[dir]) map[dir] = [];
    map[dir].push(f);
  }
  return map;
}

async function main() {
  const frontend = await buildFrontendInventory();
  const rust = await buildRustInventory();

  const lines = [
    '# Test Coverage Inventory',
    '',
    `Generated: ${new Date().toISOString()}`,
    '',
    '## Summary',
    '',
    '| Suite | Test Files / Modules | Test Cases | Untested Source Files |',
    '|---|---|---|---|',
    `| Frontend (Vitest) | ${frontend.testEntries.length} | ${frontend.totalTests} | ${frontend.untested.length} |`,
    `| Rust (cargo test) | ${rust.testedModules.length} | ${rust.totalTests} | ${rust.untestedModules.length} |`,
    '',
    '## Frontend Test Files',
    '',
    '| Test File | Covers Source | Test Cases |',
    '|---|---|---|',
    ...frontend.testEntries.map((e) => `| \`${e.file}\` | \`${e.source}\` | ${e.count} |`),
    '',
    '## Frontend Untested Source Files',
    '',
  ];

  const feByDir = groupByDir(frontend.untested);
  for (const dir of Object.keys(feByDir).sort()) {
    lines.push(`### \`${dir}\``);
    lines.push('');
    for (const f of feByDir[dir].sort()) {
      lines.push(`- \`${f}\``);
    }
    lines.push('');
  }

  lines.push('## Rust Tested Modules');
  lines.push('');
  lines.push('| Module | Test Cases |');
  lines.push('|---|---|');
  for (const m of rust.testedModules.sort((a, b) => a.file.localeCompare(b.file))) {
    lines.push(`| \`${m.file}\` | ${m.count} |`);
  }
  lines.push('');

  lines.push('## Rust Untested Modules');
  lines.push('');
  for (const m of rust.untestedModules.sort()) {
    lines.push(`- \`${m}\``);
  }
  lines.push('');

  lines.push('## Highest-Value Coverage Gaps');
  lines.push('');
  lines.push('1. **Projects module** — ProjectDetail, BacklogView, KanbanBoard, GanttChart, TimeViews have no tests.');
  lines.push('2. **Dashboard module** — DashboardModule, widgets, cards, countdown, pomodoro lack tests.');
  lines.push('3. **Skills module** — SkillsModule and SkillLane lack tests.');
  lines.push('4. **Concierge module** — ConciergeModule and KnowledgeView lack tests.');
  lines.push('5. **Hooks** — useCmdK, useNetworkStatus, useDueNotify, useNotify lack tests.');
  lines.push('6. **Rust command modules** — projects, skills, bookmarks, dashboard, reviews, search, system, concierge, knowledge, fs, agent have no direct unit tests beyond `db.rs`.');
  lines.push('');

  await writeFile(OUT, lines.join('\n'), 'utf-8');
  console.log(`Inventory written to ${relative(ROOT, OUT)}`);
  console.log(`Frontend: ${frontend.totalTests} tests across ${frontend.testEntries.length} files; ${frontend.untested.length} untested source files.`);
  console.log(`Rust: ${rust.totalTests} tests across ${rust.testedModules.length} modules; ${rust.untestedModules.length} untested modules.`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

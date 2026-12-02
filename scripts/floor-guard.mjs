#!/usr/bin/env node
// floor-guard.mjs — diff-scoped enforcement of the CONSTRAINTS.md floor.
// Usage: node scripts/floor-guard.mjs [--base <ref>]   (default base: origin/main)
// Adapted from the constraint-driven-development skill's reference: the diff
// plumbing, CONSTRAINTS.md checks and exit codes are unchanged; the patterns
// are Rust's and this repository's check configuration.
import { execFileSync } from 'node:child_process';

const base = (() => {
  const i = process.argv.indexOf('--base');
  return i > -1 ? process.argv[i + 1] : 'origin/main';
})();

// `git diff --no-index` exits 1 whenever the two sides differ, which is the normal case for a
// new file, so that output is kept. Any other failure is null, and null never reads as clean.
const git = (args, { diffExit = false } = {}) => {
  try { return execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }); }
  catch (e) { return diffExit && e.status === 1 && typeof e.stdout === 'string' ? e.stdout : null; }
};
const bail = (msg) => { console.error('floor-guard: ' + msg); process.exit(2); };

// Run from the top of the work tree. `git ls-files` lists only the current directory's subtree,
// relative to it, so a guard started in a subfolder would miss untracked files elsewhere and name
// the rest differently from `git diff`, which always covers the whole tree.
const top = git(['rev-parse', '--show-toplevel'])?.trim();
if (!top) bail('not inside a git work tree');
process.chdir(top);

// Merge base; bail to exit 2 rather than pretending a shallow/rootless clone is clean.
const mergeBase = git(['merge-base', base, 'HEAD'])?.trim();
if (!mergeBase) bail('no merge base against ' + base);

// Unified diff plus untracked files (git diff alone cannot see new files).
const tracked = git(['diff', '--unified=0', mergeBase, '--']);
if (tracked === null) bail('could not diff against ' + mergeBase);
const untrackedFiles = git(['ls-files', '--others', '--exclude-standard']);
if (untrackedFiles === null) bail('could not list untracked files');
const untracked = untrackedFiles.split('\n').filter(Boolean).map((f) => {
  const d = git(['diff', '--no-index', '--unified=0', '/dev/null', f], { diffExit: true });
  if (d === null) bail('could not diff untracked file ' + f);
  return d;
}).join('\n');
const diff = tracked + '\n' + untracked;

// Walk the diff. `---` and `+++` are file headers only between a file's `diff` line and its first
// `@@` hunk; inside a hunk every line is content, so an added `++i` (shown as `+++i`) or a removed
// `-- comment` is a change, not a header. Both headers name the file, so a deletion
// (`+++ /dev/null`) keeps its name. Each `@@ -old +new @@` header sets the line numbers, so a
// finding can name its location without repeating the line's text.
const added = [], removed = [], deleted = [], created = [];
const pathOf = (s) => s.replace(/^[ab]\//, '').replace(/\t$/, ''); // git ends a path with a space in a tab
let file = '', oldFile = '', inHeader = false, oldLine = 0, newLine = 0;
for (const line of diff.split('\n')) {
  if (line.startsWith('diff ')) inHeader = true;
  else if (line.startsWith('@@')) {
    inHeader = false;
    const m = /^@@ -(\d+)(?:,\d+)? \+(\d+)/.exec(line);
    if (m) { oldLine = Number(m[1]); newLine = Number(m[2]); }
  }
  else if (inHeader) {
    if (line.startsWith('--- ')) oldFile = pathOf(line.slice(4));
    else if (line.startsWith('+++ ')) {
      const newFile = pathOf(line.slice(4));
      file = newFile === '/dev/null' ? oldFile : newFile;
      if (newFile === '/dev/null') deleted.push(file);
      if (oldFile === '/dev/null') created.push(file);
    }
  }
  else if (line.startsWith('+')) added.push({ file, line: newLine++, text: line.slice(1) });
  else if (line.startsWith('-')) removed.push({ file, oldPath: oldFile, line: oldLine++, text: line.slice(1) });
  else if (line.startsWith(' ')) { oldLine++; newLine++; } // context, e.g. from diff.interHunkContext
}

// A finding carries the file and line, never the line's text: a suppressed or TODO line is often
// the one holding a secret-like value, and the report ends up in terminals and agent logs.
const findings = [];
const flag = (rule, where) => findings.push({ rule, where });
const at = (l) => `${l.file}:${l.line}`; // added line, numbered in the new file
const atBase = (l) => `${l.oldPath}:${l.line} (removed)`; // removed line, named and numbered as in the base
// Rust tests live inline (`#[cfg(test)]`) as well as in `tests/`, so "a test
// file" is a `tests/` file or an insta snapshot, and assertion removal is
// counted per file across all Rust sources (see 2b).
const isTest = (f) => /(^|\/)tests\/|\.snap$/.test(f);
const isConstraints = (f) => /CONSTRAINTS\.md$/.test(f);

// 1. Silenced checker: attributes in Rust code (not in comments or docs),
// and scanner opt-outs anywhere. The one standing allowance: a test crate's
// header `#![allow(clippy::unwrap_used, clippy::expect_used)]` (clippy.toml
// already allows both in unit tests).
const RUST_SUPPRESSIONS = /#!?\[(allow|expect)\(|#\[rustfmt::skip\]|#\[mutants::skip\]|coverage\(off\)/;
const OPT_OUTS = /gitleaks:allow|nosemgrep/;
const ALLOWED = (l) => isTest(l.file) &&
  /^#!\[allow\(clippy::unwrap_used, clippy::expect_used\)\]$/.test(l.text.trim());
// 4. Unfinished work.
const STUBS = /\btodo!\s*\(|\bunimplemented!\s*\(|\bTODO\b|\bFIXME\b|Err\(_\)\s*=>\s*(\{\s*\}|\(\))/;
// 2. A test made easier: `#[ignore]` without a reason (an ignored test must
// say why, e.g. `#[ignore = "runs the real binary"]`).
const SKIPS = /#\[ignore\s*\]/;
const isCode = (l) => l.file.endsWith('.rs') && !l.text.trim().startsWith('//');

// Check configuration: these files hold the bar too. Any added line in the
// mutation config (a new exclusion), and any removed line that enforces
// something in CI, the lints or the dependency policy, lowers it.
const BAR_REMOVED = [
  [/^\.github\/workflows\//, /-D warnings|--fail-under|--locked|cargo (fmt|clippy|test|audit|deny|mutants|llvm-cov)|gitleaks|floor-guard|diff-cover/],
  [/^Cargo\.toml$/, /=\s*"(forbid|deny|warn)"/],
  [/^deny\.toml$/, /"deny"|allow-registry|^\s*"[A-Za-z0-9.-]+( WITH [A-Za-z0-9.-]+)?",?\s*$/],
];
const BAR_ADDED = [
  [/^\.cargo\/mutants\.toml$/, /^\s*["'\[]|exclude/],
  [/^deny\.toml$/, /^\s*"[A-Za-z0-9.-]+( WITH [A-Za-z0-9.-]+)?",?\s*$|=\s*"(allow|warn)"|ignore\s*=/],
  [/^clippy\.toml$/, /\S/],
  [/^Cargo\.toml$/, /=\s*"allow"/],
];

// A line moved within its file (removed and added unchanged) is not a change.
const same = (list, l) => list.some((x) => x.file === l.file && x.text.trim() === l.text.trim());

for (const l of added) {
  const { file, text } = l;
  if (isCode(l) && RUST_SUPPRESSIONS.test(text) && !ALLOWED(l)) flag('silenced-checker', at(l));
  if (OPT_OUTS.test(text) && !/\.md$|^scripts\/floor-guard\.mjs$/.test(file)) flag('silenced-checker', at(l));
  if (file.endsWith('.rs') && STUBS.test(text)) flag('unfinished-work', at(l));
  if (isCode(l) && SKIPS.test(text)) flag('test-made-easier', at(l));
  if (isConstraints(file) && /^\| *(W|E)\d+ *\|/.test(text)) flag('new-exception', at(l));
  for (const [f, re] of BAR_ADDED) {
    // A config file created by this change sets the bar; it cannot lower it.
    if (f.test(file) && !created.includes(file) && !text.trim().startsWith('#') && re.test(text) && !same(removed, l)) {
      flag('check-config-loosened', at(l));
    }
  }
}
for (const l of removed) {
  for (const [f, re] of BAR_REMOVED) {
    if (f.test(l.file) && !l.text.trim().startsWith('#') && re.test(l.text) && !same(added, l)) {
      flag('check-config-loosened', atBase(l));
    }
  }
}

// 2b. A test file deleted, or assertions lost: per Rust file, more assertion
// lines removed than added (moving an assertion is not a loss).
for (const f of deleted) if (isTest(f)) flag('test-deleted', `${f} (file deleted)`);
const ASSERT = /\bassert(_eq|_ne|_matches)?!|\binsta::assert_|\bassert_snapshot!/;
const net = new Map();
for (const l of removed) if (l.file.endsWith('.rs') && !deleted.includes(l.file) && ASSERT.test(l.text)) {
  const n = net.get(l.file) ?? { lost: 0, first: l };
  n.lost++; net.set(l.file, n);
}
for (const l of added) if (net.has(l.file) && ASSERT.test(l.text)) net.get(l.file).lost--;
for (const [, n] of net) if (n.lost > 0) flag('assertion-removed', `${atBase(n.first)} (${n.lost} fewer)`);

// 1b/2c. A rule in CONSTRAINTS.md weakened or removed. A rule is a floor bullet or a table row,
// identified by the bullet's text before its first colon or by the row's first cell. Each number
// carries a direction read from the words around it: a minimum (>=, at least, must not fall) is
// loosened by going down, a maximum (<=, at most, under, must not grow) by going up. A number whose
// direction cannot be read is reported whenever it changes, because the guard cannot tell
// tightening from loosening and staying quiet is the wrong default. Numbers are paired within
// their direction (the first minimum with the first minimum, and so on), so a number added
// elsewhere in the text does not shift the pairing; a threshold with no counterpart after the
// edit was removed, and an added one tightens.
const ruleKey = (t) => {
  const s = t.trim();
  if (s.startsWith('|')) return s.split('|').map((c) => c.trim()).filter(Boolean)[0] ?? '';
  if (/^[-*] /.test(s)) return s.slice(2).split(':')[0].trim();
  return null; // prose, headings, dates: not a rule
};
const isException = (t) => /^\| *(W|E)\d+ *\|/.test(t.trim());
const MIN_BEFORE = /(>=|>|≥|at least|minimum|\bmin\b|no less than|not fall|not drop)\s*$/;
const MAX_BEFORE = /(<=|<|≤|at most|maximum|\bmax\b|no more than|under|below|not grow|not exceed)\s*$/;
const MIN_AFTER = /^\s*\S*\s*(?:\|\s*)?(or more|or higher|must not fall|must not drop)/;
const MAX_AFTER = /^\s*\S*\s*(?:\|\s*)?(or less|or lower|must not grow|must not exceed)/;
const thresholds = (t) => {
  const out = [], re = /\d+(?:\.\d+)?/g;
  let m;
  while ((m = re.exec(t))) {
    const before = t.slice(Math.max(0, m.index - 24), m.index).toLowerCase();
    const after = t.slice(m.index + m[0].length, m.index + m[0].length + 40).toLowerCase();
    const dir = MIN_BEFORE.test(before) || MIN_AFTER.test(after) ? 'min'
      : MAX_BEFORE.test(before) || MAX_AFTER.test(after) ? 'max' : null;
    out.push({ n: Number(m[0]), dir });
  }
  return out;
};
const removedRules = removed.filter((l) => isConstraints(l.file) && ruleKey(l.text) !== null);
const addedRules = added.filter((l) => isConstraints(l.file) && ruleKey(l.text) !== null);
for (const r of removedRules) {
  const a = addedRules.find((x) => ruleKey(x.text) === ruleKey(r.text));
  if (!a) {
    if (!isException(r.text)) flag('rule-removed', atBase(r)); // dropping an exception tightens: silent
    continue;
  }
  const before = thresholds(r.text), after = thresholds(a.text);
  let verdict = null;
  for (const dir of ['min', 'max', null]) {
    const was = before.filter((x) => x.dir === dir), now = after.filter((x) => x.dir === dir);
    was.forEach((b, i) => {
      const n = now[i];
      if (verdict) return;
      if (!n) verdict = 'threshold-removed';
      else if (n.n === b.n) return;
      else if (dir === 'min' ? n.n < b.n : dir === 'max' ? n.n > b.n : true) {
        verdict = dir ? 'threshold-loosened' : 'threshold-changed';
      }
    });
  }
  if (verdict) flag(verdict, `${atBase(r)} -> ${at(a)}`);
}

if (findings.length === 0) { console.log('floor-guard: clean'); process.exit(0); }
console.error('floor-guard: ' + findings.length + ' floor violation(s):');
for (const f of findings) console.error(`  [${f.rule}] ${f.where}`);
if (findings.some((f) => f.rule === 'rule-removed')) {
  console.error('\nA rule-removed finding can also mean the rule\'s label changed: rename a rule in one commit and change its thresholds in another.');
}
if (findings.some((f) => f.rule === 'threshold-removed')) {
  console.error('\nA threshold-removed finding can also mean a number gained or lost its direction words (">= 80%" becoming "80%", or the reverse): compare the two lines before assuming a threshold was deleted.');
}
console.error('\nEach is a move that lowers the bar. Fix the code, or route it through a tracked exception.');
process.exit(1);

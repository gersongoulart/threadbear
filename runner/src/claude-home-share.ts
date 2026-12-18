// What every extra local Claude login shares with the main one (~/.claude).
// Each extra login (accounts/claude-1, claude-2, ...) is its own
// CLAUDE_CONFIG_DIR (accounts.ts), and Claude Code reads CLAUDE.md, skills/
// and projects/<slug>/memory/ from that folder alone. Without this, a fork
// user adding a second Claude login starts with none of their global rules,
// skills or project memories (Mike's Mac only had them via retired Token Stats
// symlinks).
//
// Mirrors codex-home-share.ts: links, never copies, so an edit in ~/.claude
// reaches every login at once. Never replaces a real file or folder a login
// owns itself, and leaves auth, .claude.json and session transcripts alone.
//
// Skills are linked one by one: Claude Code makes a skills/ in every login for
// the skills its account syncs (skills/synced) and its bin (skills/.trash), so
// a link for the whole folder found its name taken and no skill was shared
// (claude-1, 18 Dec 2026).
//
// Plugins aren't linked. Claude Code has a setting for where they live
// (CLAUDE_CODE_PLUGIN_CACHE_DIR), and an extra login's sessions get the main
// login's folder, so installs, updates and versions in use are kept by Claude
// Code itself as for two sessions on one login. Account-synced plugins sit
// there in a folder per account. Which are on is in each login's
// settings.json, so the main login's list goes with the session (sharedPlugins).
// Tried on CLI 2.1.352, 18 Dec 2026.
import fs from 'node:fs';
import path from 'node:path';
import { linkTargetInside, sameLinkTarget, symlinkTypeFor } from './codex-home-share.ts';
import { atomicWriteFileSync } from './fsutil.ts';
import { homeSlug } from './memory-sync.ts';

// `failed`: links that couldn't be made, so something is missing on the login.
// `skipped` has those too, and what the login has of its own.
export type ClaudeShareReport = { changes: string[]; skipped: string[]; failed: string[] };

// rules/: Claude Code's always-on rules, which the memory vault guards (vault-rules.ts).
const TOP_LEVEL = ['CLAUDE.md', 'rules'] as const;

function realOr(p: string): string {
  try {
    return fs.realpathSync(p);
  } catch {
    return path.resolve(p);
  }
}

function isLink(p: string): boolean {
  try {
    return fs.lstatSync(p).isSymbolicLink();
  } catch {
    return false;
  }
}

export function sameClaudeHome(a: string, b: string): boolean {
  return realOr(a) === realOr(b);
}

function linkTo(target: string, link: string, report: ClaudeShareReport, platform: NodeJS.Platform): void {
  if (!fs.existsSync(target)) {
    if (isLink(link) && fs.readlinkSync(link) === target) {
      fs.unlinkSync(link);
      report.changes.push(`removed ${link} (${target} is gone)`);
    }
    return;
  }
  if (isLink(link)) {
    const dest = fs.readlinkSync(link);
    if (dest === target || realOr(link) === realOr(target)) return;
    if (fs.existsSync(link)) {
      report.skipped.push(`${link} points somewhere else`);
      return;
    }
    fs.unlinkSync(link);
  } else if (fs.existsSync(link)) {
    report.skipped.push(`${link} is the login's own, not a link to ${target}`);
    return;
  }
  try {
    fs.mkdirSync(path.dirname(link), { recursive: true });
    const folder = fs.statSync(target).isDirectory();
    const type = platform === 'win32' ? (folder ? 'junction' : 'file') : undefined;
    fs.symlinkSync(target, link, type);
    report.changes.push(`linked ${link} -> ${target}`);
  } catch (e) {
    failed(link, e, report);
  }
}

function failed(link: string, e: unknown, report: ClaudeShareReport): void {
  // Two threads starting at once on one login: the other made it.
  if ((e as NodeJS.ErrnoException).code === 'EEXIST') return;
  const said = `${link}: ${(e as Error).message}`;
  report.skipped.push(said);
  report.failed.push(said);
}

// Claude Code's own in a skills/ folder: each account's synced skills, its bin.
const ownToLogin = (name: string) => name.startsWith('.') || name === 'synced';

function skillNames(dir: string): string[] {
  try {
    return fs.readdirSync(dir).filter((n) => !ownToLogin(n) && fs.statSync(path.join(dir, n), { throwIfNoEntry: false })?.isDirectory()).sort();
  } catch {
    return [];
  }
}

function shareSkills(mainDir: string, loginDir: string, report: ClaudeShareReport, platform: NodeJS.Platform): void {
  const from = path.join(mainDir, 'skills');
  const to = path.join(loginDir, 'skills');
  const names = skillNames(from);
  const link = (name: string, dir: string) => fs.symlinkSync(path.join(from, name), path.join(dir, name), symlinkTypeFor(path.join(from, name), platform));

  if (isLink(to)) {
    const whole = sameLinkTarget(to, fs.readlinkSync(to), from) || realOr(to) === realOr(from);
    if (!whole && fs.existsSync(to)) {
      report.skipped.push(`${to} points somewhere else`);
      return;
    }
    // A link for the whole folder, as this and login-share.ts make or made:
    // this login's synced skills and bin would go in the main login's. A
    // folder with the links in it takes its place.
    const made = fs.mkdtempSync(`${to}.sharing-`);
    try {
      for (const name of names) link(name, made);
      fs.unlinkSync(to);
      fs.renameSync(made, to);
      report.changes.push(`${to} is a folder of links, not one link`);
    } catch (e) {
      fs.rmSync(made, { recursive: true, force: true });
      failed(to, e, report);
    }
    return;
  }
  if (!names.length && !fs.existsSync(to)) return;
  fs.mkdirSync(to, { recursive: true });
  for (const name of names) {
    const target = path.join(from, name);
    const at = path.join(to, name);
    try {
      if (isLink(at)) {
        if (sameLinkTarget(at, fs.readlinkSync(at), target)) continue;
        // One made by hand to the same skill goes through the main login's
        // from now on, so it goes when the main login's does.
        if (fs.existsSync(at) && realOr(at) !== realOr(target)) {
          report.skipped.push(`${at} points somewhere else`);
          continue;
        }
        fs.unlinkSync(at);
      } else if (fs.existsSync(at)) {
        report.skipped.push(`${at} is the login's own, not a link to ${target}`);
        continue;
      }
      link(name, to);
      report.changes.push(`linked ${at} -> ${target}`);
    } catch (e) {
      failed(at, e, report);
    }
  }
  for (const name of fs.readdirSync(to)) {
    const at = path.join(to, name);
    if (!isLink(at) || names.includes(name) || !linkTargetInside(at, fs.readlinkSync(at), from)) continue;
    fs.unlinkSync(at);
    report.changes.push(`removed ${at} (the main login no longer has it)`);
  }
}

type Enabled = Record<string, unknown>;

// A settings file's enabledPlugins: {} when there's no file, undefined when
// it can't be read (half written, say).
function enabledIn(file: string): Enabled | undefined {
  let text: string;
  try {
    text = fs.readFileSync(file, 'utf8');
  } catch (e) {
    return (e as NodeJS.ErrnoException).code === 'ENOENT' ? {} : undefined;
  }
  try {
    return enabledOf(JSON.parse(text));
  } catch {
    return undefined;
  }
}

function enabledOf(settings: unknown): Enabled {
  const on = (settings as { enabledPlugins?: unknown } | null)?.enabledPlugins;
  return on && typeof on === 'object' && !Array.isArray(on) ? (on as Enabled) : {};
}

function hasPlugins(store: string): boolean {
  try {
    const { plugins } = JSON.parse(fs.readFileSync(path.join(store, 'installed_plugins.json'), 'utf8')) as { plugins?: object };
    return Object.keys(plugins ?? {}).length > 0;
  } catch {
    return false;
  }
}

export type SharedPlugins = { store: string; enabled: Enabled };

/**
 * The main login's plugins for a session on `loginDir`: the folder they live in
 * and which are on, to go as the session's own settings. Undefined when there's
 * nothing to share, and the login runs on its own plugins. Only reads.
 *
 * A session's settings sit above a folder's, where the main login's user
 * settings sit below, so a plugin the folder's settings name is left to them.
 * `untrusted`: the settings of an untrusted folder, which come as the
 * session's own already (claude-trust.ts).
 */
export function sharedPlugins(mainDir: string, loginDir: string, opts: { cwd: string; untrusted?: Record<string, unknown> }): SharedPlugins | undefined {
  if (sameClaudeHome(mainDir, loginDir)) return undefined;
  const store = realOr(path.join(mainDir, 'plugins'));
  const main = enabledIn(path.join(mainDir, 'settings.json'));
  if (!main || !hasPlugins(store)) return undefined;
  const own = enabledIn(path.join(loginDir, 'settings.json')) ?? {};
  const enabled: Enabled = { ...main };
  for (const [id, on] of Object.entries(own)) {
    // Turned off on this login alone: its own choice. On here but not on the
    // main login: off, or Claude Code would download a plugin uninstalled
    // there again.
    if (on === false) delete enabled[id];
    else if (!(id in main)) enabled[id] = false;
  }
  if (opts.untrusted) return { store, enabled: { ...enabled, ...enabledOf(opts.untrusted) } };
  const mainSettings = realOr(path.join(mainDir, 'settings.json'));
  for (const name of ['settings.json', 'settings.local.json']) {
    const file = path.join(opts.cwd, '.claude', name);
    if (realOr(file) === mainSettings) continue;
    for (const id of Object.keys(enabledIn(file) ?? {})) delete enabled[id];
  }
  return { store, enabled };
}

const SEEN_FILE = '.threadbear-plugins.json';

/**
 * Plugins turned on for this login alone, which sharedPlugins leaves off, not
 * said before. One the main login has had is never among them: it was taken off
 * there. What's been seen is kept in the login's folder.
 */
export function newlyLeftOut(mainDir: string, loginDir: string): string[] {
  const main = enabledIn(path.join(mainDir, 'settings.json'));
  const own = enabledIn(path.join(loginDir, 'settings.json'));
  if (!main || !own) return [];
  const file = path.join(loginDir, SEEN_FILE);
  let before: string[] = [];
  try {
    const { seen } = JSON.parse(fs.readFileSync(file, 'utf8')) as { seen?: unknown };
    if (Array.isArray(seen)) before = seen.filter((x): x is string => typeof x === 'string');
  } catch {
    // None yet.
  }
  const left = Object.keys(own).filter((id) => own[id] !== false && !(id in main) && !before.includes(id));
  const seen = [...new Set([...before, ...Object.keys(main), ...left])].sort();
  if (seen.length !== before.length) atomicWriteFileSync(file, JSON.stringify({ seen }, null, 2) + '\n');
  return left;
}

/**
 * Where the main login's plugins live, and the link to it if it is one, for
 * threads below Full access to keep out of: a plugin's hooks run in every
 * session. Claude Code looks after ~/.claude, not a folder a link there leads to.
 */
export function pluginStorePaths(mainDir: string): string[] {
  const at = path.join(mainDir, 'plugins');
  return fs.existsSync(at) ? [...new Set([realOr(at), at])] : [];
}

/**
 * Links CLAUDE.md, rules/, each skill and (when `cwd` has a project memory dir in
 * `mainDir`) projects/<slug>/memory from `loginDir` back to `mainDir`.
 * Safe to call before every session start: once linked, it only checks.
 */
export function shareClaudeHome(
  mainDir: string,
  loginDir: string,
  opts: { cwd?: string; platform?: NodeJS.Platform } = {},
): ClaudeShareReport {
  const report: ClaudeShareReport = { changes: [], skipped: [], failed: [] };
  if (!fs.existsSync(mainDir) || !fs.existsSync(loginDir) || sameClaudeHome(mainDir, loginDir)) return report;
  const platform = opts.platform ?? process.platform;
  const steps: (() => void)[] = TOP_LEVEL.map((name) => () => linkTo(path.join(mainDir, name), path.join(loginDir, name), report, platform));
  steps.push(() => shareSkills(mainDir, loginDir, report, platform));
  if (opts.cwd) {
    const slug = homeSlug(realOr(opts.cwd));
    const mainMem = path.join(mainDir, 'projects', slug, 'memory');
    const loginMem = path.join(loginDir, 'projects', slug, 'memory');
    steps.push(() => {
      if (fs.existsSync(mainMem)) linkTo(mainMem, loginMem, report, platform);
    });
  }
  for (const step of steps) {
    try {
      step();
    } catch (e) {
      report.skipped.push((e as Error).message);
    }
  }
  return report;
}

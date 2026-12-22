// Moves ~/.claude's skills and plugins into ~/.agents, leaving links. Claude Code's lists keep
// the plugins' old paths, which go on working through the link (tried on CLI 2.1.352).
import fs from 'node:fs';
import path from 'node:path';
import { symlinkTypeFor } from './codex-home-share.ts';

export type MoveReport = { moved: string[]; left: string[] };

export function moveToAgents(claudeDir: string, agentsDir: string, opts: { apply: boolean }): MoveReport {
  const report: MoveReport = { moved: [], left: [] };
  const move = (from: string, to: string) => {
    const at = fs.lstatSync(from, { throwIfNoEntry: false });
    // Not there, or a link already: nothing of its own to move.
    if (!at?.isDirectory()) return;
    if (fs.lstatSync(to, { throwIfNoEntry: false })) {
      report.left.push(`${from}: ${to} is already there`);
      return;
    }
    if (opts.apply) {
      try {
        fs.mkdirSync(path.dirname(to), { recursive: true });
        fs.renameSync(from, to);
        try {
          fs.symlinkSync(to, from, symlinkTypeFor(to));
        } catch (e) {
          fs.renameSync(to, from);
          throw e;
        }
      } catch (e) {
        report.left.push(`${from}: ${(e as Error).message}`);
        return;
      }
    }
    report.moved.push(`${from} -> ${to}`);
  };
  move(path.join(claudeDir, 'plugins'), path.join(agentsDir, 'plugins'));
  const skills = path.join(claudeDir, 'skills');
  const names = fs.existsSync(skills) ? fs.readdirSync(skills).sort() : [];
  // synced and the hidden ones are Claude Code's, for the signed-in account.
  for (const name of names) if (!name.startsWith('.') && name !== 'synced') move(path.join(skills, name), path.join(agentsDir, 'skills', name));
  return report;
}

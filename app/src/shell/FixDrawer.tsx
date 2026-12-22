// SPDX-License-Identifier: Apache-2.0
// The fix drawer (docs/03-ui-design/04-behavior/fixes.md): plan, then preview (untick steps),
// then apply. Applying starts a background task (Tasks.tsx): the drawer shows its progress bar
// and live output, and can be closed while it runs; the task goes on in the dock.
// Admin steps make polkit ask for the password.

import { createContext, useContext, useEffect, useRef, useState } from "react";
import { type FixPlan, callIsAdmin, getFixPlan, toAppError } from "../api";
import { AlertBanner } from "../components/AlertBanner";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { StatusBadge } from "../components/StatusBadge";
import { bytes } from "../metrics";
import { useUi } from "../ui";
import { useAccess } from "../access";
import { Drawer } from "./Drawer";
import { type Task, TaskBar, TaskLog, isBusy, knowsPercent, taskLabel, taskPercent, useTasks, workedOut } from "./Tasks";

export { FIX_DONE_EVENT, FIX_CHECKED_EVENT, VERIFY_WAITS_MS, type FixDone } from "./Tasks";

/** Opens the fix drawer from anywhere: `openFix("storage.free_space")`. */
export const FixContext = createContext<(action: string, subject?: string) => void>(() => undefined);
export const useFix = () => useContext(FixContext);

const UNDO: Record<string, [Parameters<typeof StatusBadge>[0]["variant"], string]> = { full: ["ok", "Reversible"], regenerates: ["info", "Regenerates"], none: ["warn", "Irreversible"] };

/** Quick fixes whose drawer closes by itself shortly after they worked: nothing more to read. */
// An installed update closes too, so the new version can open by itself.
export const CLOSES_BY_ITSELF = new Set(["containers.start", "containers.stop", "containers.restart", "system.update_deecure"]);
/** How long "Done" stays before such a drawer closes: long enough to see the tick. */
export const CLOSE_AFTER_MS = 500;

type Phase = { kind: "loading" } | { kind: "error"; message: string } | { kind: "preview" };

/**
 * `task` opens the drawer on a task that already runs or ran (from the dock); without it the
 * drawer plans the fix first. `onTask` is told the ID once Apply starts a task.
 */
export function FixDrawer({ action, subject, task: taskId, onTask, onClose }: { action: string; subject?: string; task?: string; onTask?: (id: string) => void; onClose: () => void }) {
  const { mode } = useUi();
  const access = useAccess();
  const tasks = useTasks();
  const [plan, setPlan] = useState<FixPlan | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [id, setId] = useState<string | undefined>(taskId);
  const task = id ? tasks.tasks.find((t) => t.id === id) : undefined;
  const { view, close } = tasks;
  // Seen running here: a quick fix that then works closes by itself.
  const watched = useRef(false);
  if (task && isBusy(task)) watched.current = true;

  useEffect(() => {
    if (!id) return;
    view(id);
    return () => close(id);
  }, [id, view, close]);

  useEffect(() => {
    if (taskId) return;
    getFixPlan(action, subject).then(
      (p) => {
        setPlan(p);
        setChosen(new Set(p.steps.filter((s) => s.checked).map((s) => s.id)));
        setPhase({ kind: "preview" });
      },
      (e) => setPhase({ kind: "error", message: toAppError(e).message }),
    );
  }, [action, subject, taskId]);

  // A quick fix that worked closes by itself; closing it sooner by hand is fine too.
  const closeSoon = Boolean(task && watched.current && task.state === "finished" && workedOut(task) && CLOSES_BY_ITSELF.has(action));
  useEffect(() => {
    if (!closeSoon) return;
    const timer = setTimeout(onClose, CLOSE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [closeSoon, onClose]);

  if (task) return <TaskDrawer task={task} expert={mode === "expert"} closeSoon={closeSoon} onClose={onClose} />;

  const apply = () => {
    if (!plan) return;
    const started = tasks.start(action, subject, plan, picked);
    setId(started);
    onTask?.(started);
  };

  // In Basic access, admin steps cannot be chosen (and are taken out if access changes).
  const picked = plan?.steps.filter((s) => chosen.has(s.id) && (access.full || !callIsAdmin(s.call))) ?? [];
  const blocked = plan?.steps.some((s) => callIsAdmin(s.call)) && !access.full;
  const total = picked.reduce((sum, s) => sum + (s.size ?? 0), 0);
  const admin = picked.some((s) => callIsAdmin(s.call));

  return (
    <Drawer
      title={plan?.title ?? "Fix"}
      subtitle={plan?.subtitle}
      note={phase.kind === "preview" ? (admin ? "Admin steps ask for your password once each" : "No password needed") : undefined}
      onClose={onClose}
      actions={
        phase.kind === "preview" && plan && plan.steps.length > 0 ? (
          <Button variant="primary" disabled={picked.length === 0} onClick={apply}>
            {total ? `Apply · frees ${bytes(total)}` : "Apply"}
          </Button>
        ) : phase.kind === "error" ? (
          <Button onClick={onClose}>Close</Button>
        ) : undefined
      }
    >
      {phase.kind === "loading" && <p className="muted">Working out what this fix would do…</p>}
      {phase.kind === "error" && <AlertBanner tone="crit" title="The fix could not run" text={phase.message} />}
      {plan && plan.steps.length === 0 && phase.kind === "preview" && <p className="muted">Nothing to do right now: this is already done, or there is nothing this fix could change.</p>}
      {blocked && phase.kind === "preview" && (
        <AlertBanner
          tone="info"
          title="Some steps need Full access"
          text={access.helper ? "Steps marked Admin are off in Basic access. Turn on Full access in Settings › Access to use them; your password is asked each time." : "Steps marked Admin need the DeeCure admin helper, which is not installed. The other steps work."}
        />
      )}
      {plan && plan.steps.length > 0 && phase.kind === "preview" && (
        <ul className="fix-steps">
          {plan.steps.map((s) => {
            const locked = callIsAdmin(s.call) && !access.full;
            const on = chosen.has(s.id) && !locked;
            return (
              <li key={s.id} className={on ? "" : "off"}>
                <input
                  type="checkbox"
                  aria-label={s.title}
                  checked={on}
                  disabled={locked}
                  onChange={() => {
                    const next = new Set(chosen);
                    if (on) next.delete(s.id);
                    else next.add(s.id);
                    setChosen(next);
                  }}
                />
                <span className="fix-step-body">
                  <span className="fix-step-title">{s.title}</span>
                  <span className="fix-step-desc">{s.description}</span>
                  <span className="fix-step-tags">
                    <StatusBadge variant={UNDO[s.undo][0]} label={UNDO[s.undo][1]} />
                    {callIsAdmin(s.call) && <StatusBadge variant="off" label="Admin" />}
                    {s.size ? <span className="muted">{bytes(s.size)}</span> : null}
                  </span>
                  {mode === "expert" && <code className="fix-cmd">{s.command}</code>}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </Drawer>
  );
}

/** A running or finished fix: progress bar, its steps, the live output, and how it ended. */
function TaskDrawer({ task, expert, closeSoon, onClose }: { task: Task; expert: boolean; closeSoon: boolean; onClose: () => void }) {
  const busy = isBusy(task);
  const ok = workedOut(task);
  const percent = Math.round(taskPercent(task));
  return (
    <Drawer
      title={task.plan.title}
      subtitle={task.plan.subtitle}
      closeLabel={busy ? "Run in the background" : "Close"}
      closeIcon={busy ? "minus" : "x"}
      note={busy ? "You can close this: the fix keeps running, and the task list shows it." : undefined}
      onClose={onClose}
      actions={
        busy ? (
          <Button onClick={onClose}>
            <Icon name="minus" size={14} /> Run in the background
          </Button>
        ) : (
          <Button onClick={onClose}>Close</Button>
        )
      }
    >
      <div className="task-progress">
        {/* When it ends, the banner below says how. */}
        {busy && (
          <div className="task-progress-row">
            <span className="task-progress-label" aria-live="polite">
              {taskLabel(task)}
            </span>
            {task.state === "running" && <span className="task-progress-pct">{knowsPercent(task) || percent > 0 ? `${percent}%` : ""}</span>}
          </div>
        )}
        <TaskBar task={task} />
      </div>
      <ul className="fix-steps">
        {task.steps.map((s, i) => {
          const r = task.results.find((x) => x.id === s.id);
          const now = task.state === "running" && i === task.results.length;
          return (
            <li key={s.id} className={r || now || busy ? "" : "off"}>
              {r ? (
                <span className={r.ok ? "runner-check" : "fix-fail"}>
                  <Icon name={r.ok ? "check" : "x"} size={12} strokeWidth={3} />
                </span>
              ) : now ? (
                <span className="runner-spin" aria-label="Running" />
              ) : (
                <span className="runner-dot" />
              )}
              <span className="fix-step-body">
                <span className="fix-step-title">{s.title}</span>
                <span className="fix-step-desc">{r ? r.message : s.description}</span>
                {expert && <code className="fix-cmd">{s.command}</code>}
              </span>
            </li>
          );
        })}
      </ul>
      <TaskLog task={task} />
      {task.state === "error" && <AlertBanner tone="crit" title="The fix could not run" text={task.error ?? ""} />}
      {task.state === "finished" && (
        <AlertBanner
          tone={ok ? (task.fixed === false ? "warn" : "ok") : "crit"}
          title={ok ? (task.fixed === false ? "Done, but the problem is still there" : "Done") : "A step failed; later steps did not run"}
          text={task.fixed === false ? "DeeCure checked again and the issue remains. See the details on its page." : task.fixed ? "DeeCure checked again: the issue is gone." : closeSoon ? "This closes by itself. The change is listed in Activity › DeeCure Actions." : "This change is listed in Activity › DeeCure Actions."}
        />
      )}
    </Drawer>
  );
}

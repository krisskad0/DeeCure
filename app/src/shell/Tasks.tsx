// SPDX-License-Identifier: Apache-2.0
// Fixes as background tasks (docs/03-ui-design/04-behavior/fixes.md): a fix keeps running when
// its drawer closes, with a progress bar and the live output of its commands. Running tasks,
// and finished ones nobody has looked at yet, wait in the task dock at the bottom right.

import { listen } from "@tauri-apps/api/event";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { type FixOutputEvent, type FixPlan, type FixRun, type FixStep, type FixStepEvent, type StepResult, applyFix, getStatus, toAppError } from "../api";
import { IconButton } from "../components/Button";
import { Icon } from "../components/Icon";
import { useToast } from "./Toast";

/**
 * Sent on `window` when a fix has run, with `{ action, subject, status }`, so a page can show
 * the change at once (such as a container that stopped) before its data loads again.
 */
export const FIX_DONE_EVENT = "deecure-fix-done";
export type FixDone = { action: string; subject?: string; status: FixRun["status"] };
/** Sent on `window` with `{ action }` once a fix has run and DeeCure has checked again. */
export const FIX_CHECKED_EVENT = "deecure-fix-checked";
/** When to look whether the finding is gone after a fix: about 8.5 s in all at most. */
export const VERIFY_WAITS_MS = [2500, 2000, 2000, 2000];
/** The newest lines of output kept per task; older ones are dropped. */
export const MAX_LINES = 2000;
/** How long a task that worked stays in the dock after it finished, unseen. */
export const DOCK_KEEP_MS = 8000;
/** Output arrives line by line; the window draws it at most this often. */
const FLUSH_MS = 120;

/** `running`, then `checking` (looking whether the finding is gone), then `finished`; `error` when it could not run at all. */
export type TaskState = "running" | "checking" | "finished" | "error";

/** Where apt is in the current step. A step that downloads first counts the download as its first half. */
export interface TaskProgress {
  step: string;
  phase: "download" | "install";
  text: string;
  /** True once this step has downloaded: then the download is 0 to 50% and installing 50 to 100%. */
  split: boolean;
  /** 0 to 100 for the whole step. It never goes back, even when a second apt command starts. */
  percent: number;
}

export interface TaskLine {
  step: string;
  text: string;
}

export interface Task {
  id: string;
  action: string;
  subject?: string;
  plan: FixPlan;
  /** The chosen steps, in the order they run. */
  steps: FixStep[];
  results: StepResult[];
  lines: TaskLine[];
  /** Lines dropped from the start, past MAX_LINES. */
  dropped: number;
  progress?: TaskProgress;
  state: TaskState;
  run?: FixRun;
  /** After a fix for a finding: true when the finding is gone, false when it is still there. */
  fixed: boolean | null;
  error?: string;
  startedAt: number;
  finishedAt?: number;
  /** The person has seen how it ended: it leaves the dock. */
  seen: boolean;
}

export const isBusy = (t: Task) => t.state === "running" || t.state === "checking";
/** Finished, and every step worked. */
export const workedOut = (t: Task) => t.state !== "error" && !isBusy(t) && t.results.every((r) => r.ok) && t.run?.status === "succeeded";

/** The step running now, if any. */
export function currentStep(t: Task): FixStep | undefined {
  return t.state === "running" ? t.steps[t.results.length] : undefined;
}

/** True when the running step reports how far it is (apt does). */
export function knowsPercent(t: Task): boolean {
  const step = currentStep(t);
  return step !== undefined && t.progress?.step === step.id;
}

/** How far the whole task is, 0 to 100: finished steps, plus the running step's own share. */
export function taskPercent(t: Task): number {
  const n = Math.max(t.steps.length, 1);
  if (t.state !== "running" && t.state !== "error" && workedOut(t)) return 100;
  const ok = t.results.filter((r) => r.ok).length;
  if (t.state !== "running") return (ok / n) * 100;
  const own = knowsPercent(t) ? (t.progress?.percent ?? 0) : 0;
  return Math.min(100, ((t.results.length + own / 100) / n) * 100);
}

/** One short line on where the task is. */
export function taskLabel(t: Task): string {
  if (t.state === "error") return "Could not run";
  if (t.state === "checking") return "Checking that the problem is gone";
  if (t.state === "finished") {
    if (!workedOut(t)) return "A step failed";
    return t.fixed === false ? "Done, but the problem is still there" : "Done";
  }
  const step = currentStep(t);
  if (!step) return "Finishing";
  const where = t.steps.length > 1 ? `Step ${t.results.length + 1} of ${t.steps.length}: ` : "";
  const detail = knowsPercent(t) && t.progress?.text ? t.progress.text : step.title;
  return where + detail;
}

/** The step's progress after one of apt's progress lines. */
export function nextProgress(prev: TaskProgress | undefined, step: string, phase: "download" | "install", percent: number, text: string): TaskProgress {
  const same = prev?.step === step;
  const split = (same && prev.split) || phase === "download";
  const raw = split ? (phase === "download" ? percent / 2 : 50 + percent / 2) : percent;
  return { step, phase, text, split, percent: Math.max(same ? prev.percent : 0, Math.min(100, raw)) };
}

/** Adds the output and finished steps that arrived for each task. */
export function withEvents(tasks: Task[], outputs: FixOutputEvent[], steps: FixStepEvent[]): Task[] {
  return tasks.map((t) => {
    const mine = outputs.filter((e) => e.task === t.id);
    const done = steps.filter((e) => e.task === t.id);
    if (mine.length === 0 && done.length === 0) return t;
    let lines = t.lines;
    let progress = t.progress;
    let dropped = t.dropped;
    let results = t.results;
    const added: TaskLine[] = [];
    for (const e of mine) {
      if (e.kind === "line") added.push({ step: e.step, text: e.text });
      else progress = nextProgress(progress, e.step, e.phase, e.percent, e.text);
    }
    if (added.length) {
      lines = [...lines, ...added];
      if (lines.length > MAX_LINES) {
        dropped += lines.length - MAX_LINES;
        lines = lines.slice(-MAX_LINES);
      }
    }
    for (const e of done) {
      if (!results.some((r) => r.id === e.result.id)) results = [...results, e.result];
    }
    return { ...t, lines, progress, dropped, results };
  });
}

interface TasksApi {
  tasks: Task[];
  /** Starts the chosen steps of a plan in the background. Returns the task's ID. */
  start: (action: string, subject: string | undefined, plan: FixPlan, steps: FixStep[]) => string;
  /** The task a drawer shows now: it stays out of the dock. */
  viewing: string | null;
  view: (id: string) => void;
  /** The drawer closed: a finished task counts as seen and goes away. */
  close: (id: string) => void;
  dismiss: (id: string) => void;
}

const TasksContext = createContext<TasksApi | null>(null);

export function useTasks(): TasksApi {
  const api = useContext(TasksContext);
  if (!api) throw new Error("useTasks needs a TasksProvider");
  return api;
}

let seq = 0;

export function TasksProvider({ children }: { children: ReactNode }) {
  const toast = useToast();
  const [tasks, setTasks] = useState<Task[]>([]);
  const [viewing, setViewing] = useState<string | null>(null);
  const viewingRef = useRef<string | null>(null);
  const pending = useRef<{ outputs: FixOutputEvent[]; steps: FixStepEvent[]; timer?: number }>({ outputs: [], steps: [] });

  const flush = useCallback(() => {
    const p = pending.current;
    window.clearTimeout(p.timer);
    p.timer = undefined;
    if (p.outputs.length === 0 && p.steps.length === 0) return;
    const outputs = p.outputs;
    const steps = p.steps;
    p.outputs = [];
    p.steps = [];
    setTasks((ts) => withEvents(ts, outputs, steps));
  }, []);

  // One listener for every task: each event names its task.
  useEffect(() => {
    const later = () => {
      if (pending.current.timer === undefined) pending.current.timer = window.setTimeout(flush, FLUSH_MS);
    };
    let gone = false;
    const stops: (() => void)[] = [];
    const keep = (stop: () => void) => (gone ? stop() : stops.push(stop));
    listen<FixOutputEvent>("fix-output", (e) => {
      pending.current.outputs.push(e.payload);
      later();
    }).then(keep, () => undefined);
    listen<FixStepEvent>("fix-progress", (e) => {
      pending.current.steps.push(e.payload);
      later();
    }).then(keep, () => undefined);
    return () => {
      gone = true;
      stops.forEach((stop) => stop());
      window.clearTimeout(pending.current.timer);
      pending.current.timer = undefined;
    };
  }, [flush]);

  const update = useCallback((id: string, change: (t: Task) => Task) => setTasks((ts) => ts.map((t) => (t.id === id ? change(t) : t))), []);

  const run = useCallback(
    async (id: string, action: string, subject: string | undefined, plan: FixPlan, steps: FixStep[]) => {
      let ended: Task["state"] = "finished";
      let worked = false;
      try {
        const { run } = await applyFix(
          plan,
          steps.map((s) => s.id),
          id,
        );
        flush();
        worked = run.status === "succeeded";
        const check = Boolean(plan.rule) && worked;
        update(id, (t) => ({ ...t, run, results: run.steps, state: check ? "checking" : "finished", finishedAt: check ? undefined : Date.now() }));
        window.dispatchEvent(new CustomEvent<FixDone>(FIX_DONE_EVENT, { detail: { action, subject, status: run.status } }));
        // The agent checks again right away. Some checks need a few seconds (after a package
        // install it reads apt again), so look again a few times before saying it is still there.
        let fixed: boolean | null = null;
        if (check) {
          for (const wait of VERIFY_WAITS_MS) {
            await new Promise((r) => setTimeout(r, wait));
            const status = await getStatus().catch(() => null);
            fixed = status ? !status.findings.some((f) => f.rule === plan.rule && (plan.subject === undefined || f.subject === plan.subject || f.subject === undefined)) : null;
            if (fixed !== false) break;
          }
          update(id, (t) => ({ ...t, state: "finished", fixed, finishedAt: Date.now() }));
        }
        window.dispatchEvent(new CustomEvent(FIX_CHECKED_EVENT, { detail: { action } }));
      } catch (e) {
        flush();
        ended = "error";
        update(id, (t) => ({ ...t, state: "error", error: toAppError(e).message, finishedAt: Date.now() }));
      }
      // Nobody watches it: say how it ended.
      if (viewingRef.current !== id) toast(`${ended === "error" ? "Could not run" : worked ? "Done" : "Failed"}: ${plan.title}`);
    },
    [flush, update, toast],
  );

  const start = useCallback(
    (action: string, subject: string | undefined, plan: FixPlan, steps: FixStep[]) => {
      seq += 1;
      const id = `task-${Date.now().toString(36)}-${seq}`;
      const task: Task = { id, action, subject, plan, steps, results: [], lines: [], dropped: 0, state: "running", fixed: null, startedAt: Date.now(), seen: false };
      setTasks((ts) => [...ts, task]);
      void run(id, action, subject, plan, steps);
      return id;
    },
    [run],
  );

  /** Marks a task seen; a finished, seen task that no drawer shows is let go. */
  const forget = useCallback((id: string) => {
    setTasks((ts) => ts.map((t) => (t.id === id && !isBusy(t) ? { ...t, seen: true } : t)).filter((t) => !(t.seen && t.id !== viewingRef.current)));
  }, []);

  const view = useCallback((id: string) => {
    viewingRef.current = id;
    setViewing(id);
  }, []);

  const close = useCallback(
    (id: string) => {
      if (viewingRef.current === id) {
        viewingRef.current = null;
        setViewing(null);
      }
      forget(id);
    },
    [forget],
  );

  const api = useMemo(() => ({ tasks, start, viewing, view, close, dismiss: forget }), [tasks, start, viewing, view, close, forget]);
  return <TasksContext.Provider value={api}>{children}</TasksContext.Provider>;
}

/** The task's progress bar. Striped while the running step does not say how far it is. */
export function TaskBar({ task, slim }: { task: Task; slim?: boolean }) {
  const percent = taskPercent(task);
  const tone = task.state === "error" || (task.state === "finished" && !workedOut(task)) ? "crit" : !isBusy(task) && task.fixed === false ? "warn" : !isBusy(task) ? "ok" : "";
  const busy = isBusy(task) && !knowsPercent(task);
  return (
    <div
      className={`task-bar ${slim ? "slim" : ""} ${tone} ${busy ? "is-busy" : ""}`}
      role="progressbar"
      aria-label={`${task.plan.title}: progress`}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(percent)}
    >
      <span style={{ width: `${percent}%` }} />
    </div>
  );
}

/**
 * The live output, like a terminal: each step's title, the commands it runs (`$ …`), every line
 * they print, and how the step ended. It follows the newest line unless scrolled up.
 */
export function TaskLog({ task }: { task: Task }) {
  const box = useRef<HTMLPreElement>(null);
  const follow = useRef(true);
  const [copied, setCopied] = useState(false);
  const started = task.steps.slice(0, task.state === "running" ? task.results.length + 1 : task.results.length);

  useEffect(() => {
    const el = box.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [task.lines.length, task.results.length]);

  const text = () =>
    started
      .flatMap((s) => {
        const r = task.results.find((x) => x.id === s.id);
        return [`# ${s.title}`, ...task.lines.filter((l) => l.step === s.id).map((l) => l.text), ...(r ? [`${r.ok ? "✓" : "✗"} ${r.message}`] : [])];
      })
      .join("\n");

  return (
    <section className="task-output" aria-label="Output">
      <div className="task-output-head">
        <span className="task-output-title">Output</span>
        {task.dropped > 0 && <span className="muted">{task.dropped} earlier lines not shown</span>}
        <button
          type="button"
          className="task-output-copy"
          onClick={() => {
            void navigator.clipboard?.writeText(text()).then(() => setCopied(true), () => undefined);
            window.setTimeout(() => setCopied(false), 1500);
          }}
        >
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <pre
        ref={box}
        className="log task-log"
        tabIndex={0}
        onScroll={(e) => {
          const el = e.currentTarget;
          follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
      >
        {started.map((s) => {
          const r = task.results.find((x) => x.id === s.id);
          const lines = task.lines.filter((l) => l.step === s.id);
          return (
            <span key={s.id} className="task-log-group">
              <span className="task-log-step"># {s.title}</span>
              {lines.map((l, i) => (
                <span key={i} className={l.text.startsWith("$ ") ? "task-log-cmd" : undefined}>
                  {l.text}
                </span>
              ))}
              {!r && lines.length === 0 && <span className="muted">Waiting for output…</span>}
              {r && <span className={r.ok ? "task-log-ok" : "task-log-fail"}>{`${r.ok ? "✓" : "✗"} ${r.message}`}</span>}
            </span>
          );
        })}
      </pre>
    </section>
  );
}

/** Running tasks, and finished ones not seen yet, at the bottom right. A click opens one. */
export function TaskDock({ onOpen }: { onOpen: (task: Task) => void }) {
  const { tasks, viewing, dismiss } = useTasks();
  const shown = tasks.filter((t) => t.id !== viewing && !t.seen);
  if (shown.length === 0) return null;
  const running = shown.filter(isBusy).length;
  return (
    <aside className="task-dock" aria-label={running ? `${running} running in the background` : "Finished in the background"}>
      {shown.map((t) => (
        <DockItem key={t.id} task={t} onOpen={onOpen} onDismiss={dismiss} />
      ))}
    </aside>
  );
}

function DockItem({ task, onOpen, onDismiss }: { task: Task; onOpen: (task: Task) => void; onDismiss: (id: string) => void }) {
  const busy = isBusy(task);
  const ok = workedOut(task);
  // A task that worked leaves by itself after a while; a failed one waits to be read.
  useEffect(() => {
    if (busy || !ok || task.fixed === false) return;
    const timer = window.setTimeout(() => onDismiss(task.id), DOCK_KEEP_MS);
    return () => window.clearTimeout(timer);
  }, [busy, ok, task.fixed, task.id, onDismiss]);
  return (
    <div className="task-card">
      <button type="button" className="task-card-main" onClick={() => onOpen(task)} title="Show details and output">
        <span className="task-card-icon">
          {busy ? <span className="runner-spin" aria-label="Running" /> : ok && task.fixed !== false ? <span className="runner-check"><Icon name="check" size={12} strokeWidth={3} /></span> : <span className="fix-fail"><Icon name={ok ? "excl" : "x"} size={12} strokeWidth={3} /></span>}
        </span>
        <span className="task-card-text">
          <span className="task-card-title">{task.plan.title}</span>
          <span className="task-card-sub">{taskLabel(task)}</span>
        </span>
        {busy && task.state === "running" && <span className="task-card-pct">{Math.round(taskPercent(task))}%</span>}
      </button>
      {!busy && <IconButton icon="x" label="Dismiss" onClick={() => onDismiss(task.id)} />}
      <TaskBar task={task} slim />
    </div>
  );
}

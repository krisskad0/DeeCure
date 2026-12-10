// SPDX-License-Identifier: Apache-2.0
// The fix drawer (docs/03-ui-design/04-behavior/fixes.md): plan → preview (untick steps) →
// apply with live progress → verify. Admin steps make polkit ask for the password.

import { listen } from "@tauri-apps/api/event";
import { createContext, useContext, useEffect, useState } from "react";
import { type FixPlan, type FixRun, type StepResult, applyFix, callIsAdmin, getFixPlan, getStatus, toAppError } from "../api";
import { AlertBanner } from "../components/AlertBanner";
import { Button } from "../components/Button";
import { Icon } from "../components/Icon";
import { StatusBadge } from "../components/StatusBadge";
import { bytes } from "../metrics";
import { useUi } from "../ui";
import { useAccess } from "../access";
import { Drawer } from "./Drawer";

/** Opens the fix drawer from anywhere: `openFix("storage.free_space")`. */
export const FixContext = createContext<(action: string, subject?: string) => void>(() => undefined);
export const useFix = () => useContext(FixContext);

const UNDO: Record<string, [Parameters<typeof StatusBadge>[0]["variant"], string]> = { full: ["ok", "Reversible"], regenerates: ["info", "Regenerates"], none: ["warn", "Irreversible"] };

/** Quick fixes whose drawer closes by itself shortly after they worked: nothing more to read. */
// An installed update closes too, so the new version can open by itself.
export const CLOSES_BY_ITSELF = new Set(["containers.start", "containers.stop", "containers.restart", "system.update_deecure"]);
/** How long "Done" stays before such a drawer closes: long enough to see the tick. */
export const CLOSE_AFTER_MS = 500;

/**
 * Sent on `window` when a fix has run, with `{ action, subject, status }`, so a page can show
 * the change at once (such as a container that stopped) before its data loads again.
 */
export const FIX_DONE_EVENT = "deecure-fix-done";
export type FixDone = { action: string; subject?: string; status: FixRun["status"] };

/** When to look whether the finding is gone after a fix: about 8.5 s in all at most. */
export const VERIFY_WAITS_MS = [2500, 2000, 2000, 2000];
type Phase = { kind: "loading" } | { kind: "error"; message: string } | { kind: "preview" } | { kind: "running" } | { kind: "done"; fixed: boolean | null };

export function FixDrawer({ action, subject, onClose, onDone }: { action: string; subject?: string; onClose: () => void; onDone?: () => void }) {
  const { mode } = useUi();
  const access = useAccess();
  const [plan, setPlan] = useState<FixPlan | null>(null);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [results, setResults] = useState<StepResult[]>([]);
  const [closeSoon, setCloseSoon] = useState(false);

  // A quick fix that worked closes by itself; closing it sooner by hand is fine too.
  useEffect(() => {
    if (!closeSoon) return;
    const timer = setTimeout(onClose, CLOSE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [closeSoon, onClose]);

  useEffect(() => {
    getFixPlan(action, subject).then(
      (p) => {
        setPlan(p);
        setChosen(new Set(p.steps.filter((s) => s.checked).map((s) => s.id)));
        setPhase({ kind: "preview" });
      },
      (e) => setPhase({ kind: "error", message: toAppError(e).message }),
    );
  }, [action, subject]);

  const apply = async () => {
    if (!plan) return;
    setPhase({ kind: "running" });
    setResults([]);
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await listen<StepResult>("fix-progress", (e) => setResults((r) => [...r, e.payload]));
    } catch {
      // Outside Tauri (tests) there are no events; results arrive at the end.
    }
    try {
      const { run } = await applyFix(
        plan,
        picked.map((s) => s.id),
      );
      setResults(run.steps);
      window.dispatchEvent(new CustomEvent<FixDone>(FIX_DONE_EVENT, { detail: { action, subject, status: run.status } }));
      // The agent checks again right away. Some checks need a few seconds (after a package
      // install it reads apt again), so look again a few times before saying it is still there.
      let fixed: boolean | null = null;
      if (plan.rule && run.status === "succeeded") {
        for (const wait of VERIFY_WAITS_MS) {
          await new Promise((r) => setTimeout(r, wait));
          const status = await getStatus().catch(() => null);
          fixed = status ? !status.findings.some((f) => f.rule === plan.rule && (plan.subject === undefined || f.subject === plan.subject || f.subject === undefined)) : null;
          if (fixed !== false) break;
        }
      }
      setPhase({ kind: "done", fixed });
      onDone?.();
      if (CLOSES_BY_ITSELF.has(action) && run.status === "succeeded") setCloseSoon(true);
    } catch (e) {
      setPhase({ kind: "error", message: toAppError(e).message });
    } finally {
      unlisten?.();
    }
  };

  // In Basic access, admin steps cannot be chosen (and are taken out if access changes).
  const picked = plan?.steps.filter((s) => chosen.has(s.id) && (access.full || !callIsAdmin(s.call))) ?? [];
  const blocked = plan?.steps.some((s) => callIsAdmin(s.call)) && !access.full;
  const total = picked.reduce((sum, s) => sum + (s.size ?? 0), 0);
  const admin = picked.some((s) => callIsAdmin(s.call));
  const running = phase.kind === "running";
  const result = (id: string) => results.find((r) => r.id === id);

  return (
    <Drawer
      title={plan?.title ?? "Fix"}
      subtitle={plan?.subtitle}
      note={phase.kind === "preview" ? (admin ? "Admin steps ask for your password once each" : "No password needed") : undefined}
      onClose={() => !running && onClose()}
      actions={
        phase.kind === "preview" && plan && plan.steps.length > 0 ? (
          <Button variant="primary" disabled={picked.length === 0} onClick={() => void apply()}>
            {total ? `Apply · frees ${bytes(total)}` : "Apply"}
          </Button>
        ) : phase.kind === "done" || phase.kind === "error" ? (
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
      {plan && plan.steps.length > 0 && phase.kind !== "loading" && (
        <ul className="fix-steps">
          {plan.steps.map((s) => {
            const r = result(s.id);
            const locked = callIsAdmin(s.call) && !access.full;
            const on = chosen.has(s.id) && !locked;
            return (
              <li key={s.id} className={on ? "" : "off"}>
                {phase.kind === "preview" ? (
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
                ) : r ? (
                  <span className={r.ok ? "runner-check" : "fix-fail"}>
                    <Icon name={r.ok ? "check" : "x"} size={12} strokeWidth={3} />
                  </span>
                ) : on && running ? (
                  <span className="runner-spin" aria-label="Running" />
                ) : (
                  <span className="runner-dot" />
                )}
                <span className="fix-step-body">
                  <span className="fix-step-title">{s.title}</span>
                  <span className="fix-step-desc">{r ? r.message : s.description}</span>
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
      {phase.kind === "done" && (
        <AlertBanner
          tone={results.every((r) => r.ok) ? (phase.fixed === false ? "warn" : "ok") : "crit"}
          title={results.every((r) => r.ok) ? (phase.fixed === false ? "Done, but the problem is still there" : "Done") : "A step failed; later steps did not run"}
          text={phase.fixed === false ? "DeeCure checked again and the issue remains. See the details on its page." : phase.fixed ? "DeeCure checked again: the issue is gone." : closeSoon ? "This closes by itself. The change is listed in Activity › DeeCure Actions." : "This change is listed in Activity › DeeCure Actions."}
        />
      )}
    </Drawer>
  );
}

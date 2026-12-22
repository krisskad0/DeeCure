// SPDX-License-Identifier: Apache-2.0
// The update button in the top bar (docs/03-ui-design/02-shell/top-bar.md): shown only while a
// new DeeCure release is ready to install. One click installs it at once as a background task
// (polkit asks for the password); while it installs, the button shows how far it is and opens
// the task. Installed from an APT repository, Software Updater updates DeeCure, so it stays hidden.

import { getFixPlan, getUpdateStatus, toAppError } from "../api";
import { useAccess } from "../access";
import { Button } from "../components/Button";
import { useLive } from "../useLive";
import { useFix } from "./FixDrawer";
import { isBusy, taskPercent, useTasks, workedOut } from "./Tasks";
import { useToast } from "./Toast";

export const UPDATE_ACTION = "system.update_deecure";
/** How often the button asks the agent (which checks GitHub on its own schedule). */
const LOOK_EVERY_MS = 300_000;

const load = () => getUpdateStatus();

/** Which task to show in the fix drawer. */
export type OpenTask = (task: { id: string; action: string; subject?: string }) => void;

export function UpdateButton({ onOpenTask }: { onOpenTask: OpenTask }) {
  const { data } = useLive(load, LOOK_EVERY_MS);
  const { tasks, start } = useTasks();
  const access = useAccess();
  const openFix = useFix();
  const toast = useToast();
  const version = data?.latest?.version;
  const running = tasks.find((t) => t.action === UPDATE_ACTION && isBusy(t));
  // Installed already: the window opens the new version by itself, so the button goes away.
  const installed = tasks.some((t) => t.action === UPDATE_ACTION && t.subject === version && workedOut(t));

  if (running) return <UpdateButtonView updating={Math.round(taskPercent(running))} onClick={() => onOpenTask(running)} />;
  if (!data || !data.available || !version || data.from_apt || installed) return null;

  const update = async () => {
    // In Basic access the admin step is locked: the drawer explains how to turn on Full access.
    if (!access.full) {
      openFix(UPDATE_ACTION, version);
      return;
    }
    try {
      const plan = await getFixPlan(UPDATE_ACTION, version);
      const steps = plan.steps.filter((s) => s.checked);
      if (steps.length === 0) {
        openFix(UPDATE_ACTION, version);
        return;
      }
      const id = start(UPDATE_ACTION, version, plan, steps);
      onOpenTask({ id, action: UPDATE_ACTION, subject: version });
    } catch (e) {
      toast(`The update could not start: ${toAppError(e).message}`);
    }
  };

  return <UpdateButtonView version={version} current={data.current} onClick={() => void update()} />;
}

/** How the button looks: the app's small primary button, "Update", or "Updating 45%" while it installs. */
export function UpdateButtonView(props: { version?: string; current?: string; updating?: number; onClick: () => void }) {
  if (props.updating !== undefined) {
    return (
      <Button small variant="primary" className="update-btn" onClick={props.onClick} title="DeeCure is updating: show the progress and output">
        Updating {props.updating}%
      </Button>
    );
  }
  return (
    <Button small variant="primary" className="update-btn" onClick={props.onClick} title={`Install DeeCure ${props.version} now (you are on ${props.current})`}>
      Update
    </Button>
  );
}

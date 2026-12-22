// SPDX-License-Identifier: Apache-2.0
// Overview › System Check (docs/03-ui-design/05-pages/01-overview.md): the parts of Ubuntu that
// break when software is removed, replaced, or set up wrong, with a tick or the problems for each.

import { BREAKAGE_AREAS } from "../../breakage";
import { Panel } from "../../components/Panel";
import { StatusBadge } from "../../components/StatusBadge";
import { severityVariant } from "../../status";
import { IssuesPanel } from "../IssuesPanel";
import { NoData } from "../NoData";
import type { PageProps } from "./shared";

const RANK = { info: 1, warning: 2, critical: 3 } as const;

export function OverviewSystemCheck({ report, error, now }: PageProps) {
  const findings = report?.findings ?? [];
  const inArea = (rules: string[]) => findings.filter((f) => rules.includes(f.rule));
  const all = BREAKAGE_AREAS.flatMap((a) => inArea(a.rules));
  return (
    <>
      <Panel title="What can break this system" subtitle="Software removed, replaced, or set up wrong. Checked every 15 minutes, read only." span={12}>
        {error || !report?.checked_at ? (
          <NoData error={error} waiting="The first check runs a minute after DeeCure starts." />
        ) : (
          <ul className="check-areas">
            {BREAKAGE_AREAS.map((area) => {
              const found = inArea(area.rules);
              const worst = found.reduce<keyof typeof RANK | null>((w, f) => (w === null || RANK[f.severity] > RANK[w] ? f.severity : w), null);
              return (
                <li key={area.id} className="check-area">
                  <div className="check-area-head">
                    <span className="check-area-name">{area.label}</span>
                    {worst ? <StatusBadge variant={severityVariant(worst)} /> : <StatusBadge variant="ok" label="OK" />}
                  </div>
                  <div className="muted check-area-covers">{area.covers}</div>
                  <div className="check-area-result">
                    {found.length === 0 ? "Nothing broken" : found.length === 1 ? found[0].title : `${found.length} problems: ${found[0].title}, …`}
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </Panel>
      <IssuesPanel title="Problems found" subtitle="Each shows the change recorded just before it started" findings={all} report={report} error={error} now={now} />
    </>
  );
}

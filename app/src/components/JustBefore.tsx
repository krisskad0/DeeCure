// SPDX-License-Identifier: Apache-2.0
// "Just before": the package and settings changes DeeCure recorded in the hour before a
// system-breakage warning started (docs/01-product/system-breakage/10-what-changed.md).

import { useEffect, useState } from "react";
import { getEvents, type HistoryEvent } from "../api";
import { changesBefore, gapWords, JUST_BEFORE_MS } from "../breakage";
import { href } from "../route";

export function JustBefore({ firstSeen }: { firstSeen: number }) {
  const [events, setEvents] = useState<HistoryEvent[] | null>(null);
  useEffect(() => {
    let live = true;
    getEvents(firstSeen - JUST_BEFORE_MS, {
      until: firstSeen + 15 * 60_000,
      kinds: ["package_installed", "package_upgraded", "package_removed", "config_changed"],
      limit: 50,
    })
      .then((list) => live && setEvents(changesBefore(list.events, firstSeen)))
      .catch(() => live && setEvents(null));
    return () => {
      live = false;
    };
  }, [firstSeen]);
  if (events === null) return null;
  if (events.length === 0) {
    return <p className="just-before muted">No change was recorded just before; this may be older than DeeCure's history.</p>;
  }
  const [closest, ...rest] = events;
  return (
    <p className="just-before">
      Just before: <strong>{closest.title}</strong>, {gapWords(closest.at, firstSeen)}
      {rest.length > 0 && (
        <span className="muted">
          {" "}
          (and {rest.length} more {rest.length === 1 ? "change" : "changes"})
        </span>
      )}
      {" · "}
      <a href={href("activity", "timeline")}>Activity</a>
    </p>
  );
}

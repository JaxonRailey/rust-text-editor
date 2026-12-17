// Places the commits of `git log` in lanes, to draw the graph row by row.

export interface Line {
  from: number;
  to: number;
  color: number;
}

export interface GraphRow {
  lane: number;
  /** Lines from the top edge of the row to its middle. */
  top: Line[];
  /** Lines from the middle of the row to its bottom edge. */
  bottom: Line[];
}

/** `commits` must list every child before its parents (`--date-order`). */
export function layout(commits: { hash: string; parents: string[] }[]) {
  // For each lane, the commit its line is going down to.
  const lanes: (string | null)[] = [];
  const free = () => {
    const index = lanes.indexOf(null);
    return index < 0 ? lanes.length : index;
  };
  let width = 1;
  const rows: GraphRow[] = commits.map((commit) => {
    let lane = lanes.indexOf(commit.hash);
    // A branch tip: no line comes from above.
    if (lane < 0) lane = free();
    const top: Line[] = [];
    const bottom: Line[] = [];
    lanes.forEach((target, i) => {
      if (target === null) return;
      if (target === commit.hash) {
        top.push({ from: i, to: lane, color: i });
        lanes[i] = null;
      } else {
        top.push({ from: i, to: i, color: i });
        bottom.push({ from: i, to: i, color: i });
      }
    });
    commit.parents.forEach((parent, n) => {
      // The first parent stays in the commit's lane; a merged one joins or opens another.
      let to = n === 0 ? lane : lanes.indexOf(parent);
      if (to < 0) to = free();
      lanes[to] = parent;
      bottom.push({ from: lane, to, color: n === 0 ? lane : to });
    });
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    for (const line of [...top, ...bottom]) width = Math.max(width, line.from + 1, line.to + 1);
    width = Math.max(width, lane + 1);
    return { lane, top, bottom };
  });
  return { rows, width };
}

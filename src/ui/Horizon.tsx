/**
 * The sun of Sift's own mark over a line: where it stands is what time it is,
 * or that everything is done. Drawn once, rising once.
 */
export function Horizon({ at = 0.5, width = 148 }: { at?: number; width?: number }) {
  // From one end of the line to the other, highest in the middle of the day.
  const day = Math.min(1, Math.max(0, at));
  const x = 34 + day * 80;
  const y = 58 - Math.sin(Math.PI * day) * 30;
  return (
    <svg className="sift-horizon" viewBox="0 0 148 76" width={width} aria-hidden fill="none">
      <path className="sift-horizon-path" d="M34 58C46 18 102 18 114 58" />
      <g className="sift-horizon-sun">
        <circle cx={x} cy={y} r="22" />
        <circle cx={x} cy={y} r="12" />
      </g>
      <path className="sift-horizon-line" d="M4 58.75H144M26 66.25H122M52 73.25H96" />
    </svg>
  );
}

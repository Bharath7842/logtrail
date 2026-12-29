/** The sign-in picture: one ID travelling through four pods, each pod lighting up its log line as it passes. */
const PODS = [
  { x: 40, y: 60, name: "mnp-intake", line: "Port request PRT-4821 received" },
  { x: 260, y: 150, name: "mnp-donor-operator", line: "UPC issued for PRT-4821" },
  { x: 40, y: 270, name: "mnp-clearinghouse", line: "PRT-4821 forwarded to donor" },
  { x: 260, y: 370, name: "mnp-network", line: "Routing updated PRT-4821" },
];
const ROUTE = "M130 100 C 250 100, 250 190, 350 190 S 250 310, 130 310 S 250 410, 350 410";
const NOISE = ["INFO heartbeat ok seq=54", "DEBUG pool size=8 idle=6", "INFO GET /health 200 2ms"];
const DUR = 6;

export function TraceArt() {
  return (
    <svg viewBox="0 0 480 500" className="h-auto w-full max-w-lg" role="img" aria-label="An ID moving through four pods, one log line lighting up in each">
      <defs>
        <radialGradient id="glow"><stop offset="0%" stopColor="#ffffff" /><stop offset="55%" stopColor="#a1a1aa" stopOpacity="0.6" /><stop offset="100%" stopColor="#52525b" stopOpacity="0" /></radialGradient>
        <linearGradient id="route" x1="0" x2="1" y1="0" y2="1"><stop offset="0%" stopColor="#71717a" /><stop offset="100%" stopColor="#d4d4d8" /></linearGradient>
      </defs>
      <path d={ROUTE} fill="none" stroke="url(#route)" strokeOpacity="0.25" strokeWidth="2" />
      <path d={ROUTE} fill="none" stroke="url(#route)" strokeWidth="2" strokeDasharray="4 8" className="animate-flow" />
      <circle r="14" fill="url(#glow)">
        <animateMotion dur={`${DUR}s`} repeatCount="indefinite" path={ROUTE} keyPoints="0;0.333;0.666;1" keyTimes="0;0.33;0.66;1" calcMode="linear" />
      </circle>
      {PODS.map((p, i) => (
        <g key={p.name} className="animate-float" style={{ animationDelay: `${i * 0.7}s`, transformBox: "fill-box" }}>
          <rect x={p.x} y={p.y} width="180" height="84" rx="14" fill="#18181b" fillOpacity="0.85" stroke="#ffffff" strokeOpacity="0.14" />
          <circle cx={p.x + 16} cy={p.y + 17} r="4" fill="#4ade80" />
          <circle cx={p.x + 16} cy={p.y + 17} r="8" fill="none" stroke="#4ade80" className="pulse" style={{ animationDelay: `${i * 0.5}s` }} />
          <text x={p.x + 28} y={p.y + 21} fill="#f4f4f5" fontSize="11" fontWeight="600" fontFamily="ui-monospace, monospace">{p.name}</text>
          <text x={p.x + 12} y={p.y + 41} fill="#71717a" fontSize="8.5" fontFamily="ui-monospace, monospace">{NOISE[i % 3]}</text>
          <rect x={p.x + 8} y={p.y + 49} width="164" height="15" rx="4" fill="#a1a1aa" opacity="0.12">
            <animate attributeName="opacity" values="0.12;0.12;0.7;0.25;0.12" keyTimes={`0;${(i / 4).toFixed(2)};${(i / 4 + 0.06).toFixed(2)};${(i / 4 + 0.2).toFixed(2)};1`} dur={`${DUR}s`} repeatCount="indefinite" />
          </rect>
          <text x={p.x + 12} y={p.y + 60} fill="#ffffff" fontSize="8.5" fontFamily="ui-monospace, monospace">{p.line}</text>
          <text x={p.x + 12} y={p.y + 76} fill="#71717a" fontSize="8.5" fontFamily="ui-monospace, monospace">{NOISE[(i + 1) % 3]}</text>
          <circle cx={p.x + 164} cy={p.y + 17} r="9" fill="#52525b" fillOpacity="0.25" />
          <text x={p.x + 164} y={p.y + 21} textAnchor="middle" fill="#e4e4e7" fontSize="10" fontWeight="700">{i + 1}</text>
        </g>
      ))}
    </svg>
  );
}

interface WordmarkProps {
  className?: string;
}

export function Wordmark({ className }: WordmarkProps) {
  return (
    <svg
      className={className}
      viewBox="0 0 1020 300"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
    >
      <g
        transform="translate(30, 50)"
        stroke="#ECE6D8"
        strokeWidth="38"
        strokeLinecap="round"
        strokeLinejoin="round"
        fill="none"
      >
        <g transform="translate(0, 0)">
          <path d="M 153 50 C 153 28, 136 19, 112 19 L 60 19 C 35 19, 19 36, 19 59 C 19 82, 35 100, 60 100 L 111 100 C 135 100, 153 117, 153 140 C 153 164, 136 181, 112 181 L 60 181 C 35 181, 19 171, 19 148" />
        </g>
        <g transform="translate(204, 0)">
          <line x1="19" y1="19" x2="101" y2="19" />
          <line x1="19" y1="100" x2="101" y2="100" stroke="#F89437" />
          <line x1="19" y1="181" x2="101" y2="181" />
        </g>
        <g transform="translate(356, 0)">
          <line x1="19" y1="19" x2="19" y2="181" />
          <line x1="19" y1="181" x2="81" y2="181" />
        </g>
        <g transform="translate(488, 0)">
          <line x1="19" y1="19" x2="101" y2="19" />
          <line x1="19" y1="100" x2="101" y2="100" stroke="#F89437" />
          <line x1="19" y1="181" x2="101" y2="181" />
        </g>
        <g transform="translate(640, 0)">
          <line x1="19" y1="19" x2="19" y2="181" />
          <line x1="111" y1="19" x2="38" y2="100" />
          <line x1="38" y1="100" x2="111" y2="181" />
        </g>
        <g transform="translate(802, 0)">
          <line x1="19" y1="19" x2="119" y2="19" />
          <line x1="69" y1="19" x2="69" y2="181" />
        </g>
      </g>
    </svg>
  );
}

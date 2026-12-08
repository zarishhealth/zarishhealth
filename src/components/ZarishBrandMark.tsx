import { useState } from 'react';

interface ZarishBrandMarkProps {
  dark: boolean;
}

const LIGHT_LOGO_URL =
  'https://zarishhealth.github.io/assets/brand/logo/zarishhealth-logo-horizontal-light.svg';
const DARK_LOGO_URL =
  'https://zarishhealth.github.io/assets/brand/logo/zarishhealth-logo-horizontal-dark.svg';

/**
 * Official ZarishHealth horizontal lockup backed by the published GitHub Pages
 * asset mirror, with an automatic accessible inline vector fallback when offline.
 */
export function ZarishBrandMark({ dark }: ZarishBrandMarkProps) {
  const [imageFailed, setImageFailed] = useState(false);

  if (!imageFailed) {
    return (
      <img
        src={dark ? DARK_LOGO_URL : LIGHT_LOGO_URL}
        alt="ZarishHealth"
        height={30}
        className="h-[30px] w-auto select-none"
        referrerPolicy="no-referrer"
        onError={() => setImageFailed(true)}
      />
    );
  }

  return (
    <span className="inline-flex items-center gap-2.5 select-none" aria-label="ZarishHealth">
      <svg
        width="28"
        height="28"
        viewBox="0 0 32 32"
        fill="none"
        aria-hidden="true"
        className="shrink-0"
      >
        <path
          d="M16 2.5L27 6.5V15.4C27 22.1 22.4 27.6 16 29.8C9.6 27.6 5 22.1 5 15.4V6.5L16 2.5Z"
          fill={dark ? '#3D97F7' : '#017CF5'}
        />
        <rect x="14" y="9" width="4" height="14" rx="1" fill="#FFFFFF" />
        <rect x="9" y="14" width="14" height="4" rx="1" fill="#FFFFFF" />
        <circle cx="24" cy="8.5" r="3" fill="#10B981" />
      </svg>
      <span className="text-[17px] font-bold tracking-[-0.02em] text-[#02091C] dark:text-[#F8FAFC]">
        Zarish<span className="text-[#017CF5] dark:text-[#3D97F7]">Health</span>
      </span>
    </span>
  );
}

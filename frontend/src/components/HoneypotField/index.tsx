import type { CSSProperties } from 'react';

const HIDDEN_STYLE: CSSProperties = {
    position: 'absolute',
    left: '-9999px',
    top: '-9999px',
    width: '1px',
    height: '1px',
    overflow: 'hidden',
    opacity: 0,
    pointerEvents: 'none',
};

interface HoneypotFieldProps {
    value: string;
    onChange: (value: string) => void;
    name?: string;
}

/**
 * Visually and semantically hidden decoy field to catch automated form-filling bots.
 * Excluded from tab navigation and screen readers so human users never interact with it.
 */
export default function HoneypotField({
    value,
    onChange,
    name = 'website_url',
}: HoneypotFieldProps) {
    return (
        <div style={HIDDEN_STYLE} aria-hidden="true">
            <input
                type="text"
                name={name}
                value={value}
                onChange={(e) => onChange(e.target.value)}
                tabIndex={-1}
                autoComplete="off"
                inputMode="none"
            />
        </div>
    );
}

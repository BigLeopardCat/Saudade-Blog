import { useContext } from 'react';
import { UNSAFE_LocationContext } from 'react-router-dom';

/**
 * Router-safe query param reader: returns `''` when rendered outside a Router
 * (such as standalone unit tests) and updates reactively on SPA navigation.
 */
export function useOptionalQueryParam(name: string): string {
    const ctx = useContext(UNSAFE_LocationContext);
    const search = ctx?.location?.search ?? '';
    if (!search) return '';
    return new URLSearchParams(search).get(name) ?? '';
}

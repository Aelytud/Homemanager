/** "220 W", "2.40 kW". */
export const watts = (w: number): string => (w >= 1000 ? `${(w / 1000).toFixed(2)} kW` : `${Math.round(w)} W`);
export const kwh = (n: number): string => `${n.toFixed(1)} kWh`;
/** "36 min", "2.5 h". */
export const minutes = (m: number): string => (m >= 120 ? `${(m / 60).toFixed(1)} h` : `${Math.round(m)} min`);

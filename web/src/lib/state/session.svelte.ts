import { createSession } from '@aelytud/kronos-ui';
import { api } from '../api/client.js';

/** The signed-in user (`/api/v1/auth/*`, shared by every Kronos app). */
export const session = createSession(api);

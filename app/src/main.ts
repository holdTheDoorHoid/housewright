import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { isFramed, showFramedNotice } from './lib/frame-guard';

const root = document.getElementById('app')!;
// Framed (security review WE-3): say so and do nothing else, so the worker
// and the database are never started for a hostile frame.
let app: ReturnType<typeof mount> | null = null;
if (isFramed()) showFramedNotice(root);
else app = mount(App, { target: root });
export default app;

// Entry of the UI harness gallery (#202). Development only: it is served by the
// Vite dev server at /harness/ and is not an input of `vite build`, so nothing
// here reaches the application bundle (geometry.test.mjs builds and checks).
import { mount } from 'svelte';
import Gallery from './Gallery.svelte';

if (!import.meta.env.DEV) throw new Error('The harness gallery is development only');
const target = document.getElementById('app');
if (!target) throw new Error('Missing #app mount target');
const lang = new URLSearchParams(location.search).get('lang') === 'en' ? 'en' : 'fr';
mount(Gallery, { target, props: { initialLocale: lang } });

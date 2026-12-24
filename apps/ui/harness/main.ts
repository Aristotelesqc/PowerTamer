// Entry of the UI harness gallery (#202). Development only: it is served by the
// Vite dev server at /harness/, and built only by the RenderRail browser preview
// (`vite build --mode renderrail`, #455). It is not an input of the production
// `vite build`, so nothing here reaches the application bundle (geometry.test.mjs
// builds and checks).
import { mount } from 'svelte';
import Gallery from './Gallery.svelte';
import { languageOf } from './languages';

if (!import.meta.env.DEV && !__PT_RENDERRAIL_SITE__) throw new Error('The harness gallery is development only');
const target = document.getElementById('app');
if (!target) throw new Error('Missing #app mount target');
const language = languageOf(new URLSearchParams(location.search).get('lang'));
mount(Gallery, { target, props: { initialLanguage: language } });

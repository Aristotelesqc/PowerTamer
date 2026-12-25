// Entry of the lab frame (#202): one real component, driven by the gallery over postMessage.
// Development only, like main.ts; built only by the RenderRail browser preview.
import '../src/styles/index.css';
import './lab.css';
import { mount } from 'svelte';
import Lab from './Lab.svelte';
import { catalogOf, languageOf, showLanguage } from './languages';

if (!import.meta.env.DEV && !__PT_RENDERRAIL_SITE__) throw new Error('The harness lab is development only');
const target = document.getElementById('app');
if (!target) throw new Error('Missing #app mount target');
const language = languageOf(new URLSearchParams(location.search).get('lang'));
showLanguage(language);
mount(Lab, { target, props: { locale: catalogOf(language) } });

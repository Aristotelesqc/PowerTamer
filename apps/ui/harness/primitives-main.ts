// Entry of the workbench's "Components" view (#202, #455): the primitive preview,
// alone in its frame, as `/?preview=primitives` shows it under the dev server. Its own
// page, so the RenderRail browser preview can build it without the application entry.
// Development only, like main.ts; built only by the RenderRail browser preview.
import '../src/styles/index.css';
import { mount } from 'svelte';
import { applyTheme, cachedTheme } from '../src/theme';
import PrimitivePreview from '../src/views/PrimitivePreview.svelte';
import { catalogOf, languageOf, showLanguage } from './languages';

if (!import.meta.env.DEV && !__PT_RENDERRAIL_SITE__) throw new Error('The primitive preview is development only');
const target = document.getElementById('app');
if (!target) throw new Error('Missing #app mount target');
const language = languageOf(new URLSearchParams(location.search).get('lang'));
await applyTheme(cachedTheme());
showLanguage(language);
mount(PrimitivePreview, { target, props: { locale: catalogOf(language), lang: language.tag } });

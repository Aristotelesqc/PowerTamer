// Label window of the Monitors page's Identify command. The native side sets the label before load.
import './styles/index.css';
import { mount } from 'svelte';
import IdentifyLabel from './views/IdentifyLabel.svelte';
import { cachedTheme } from './theme';

// Follow the theme chosen in PowerTamer, not only the Windows one. Only the attribute: the label
// windows have no capability, so the native part of applyTheme would fail here.
const theme = cachedTheme();
if (theme !== 'system') document.documentElement.dataset.theme = theme;

const target = document.getElementById('app');
const label = (window as { __PT_IDENTIFY_LABEL__?: unknown }).__PT_IDENTIFY_LABEL__;
if (target) mount(IdentifyLabel, { target, props: { label: typeof label === 'string' ? label : '' } });

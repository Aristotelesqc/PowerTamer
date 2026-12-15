// Label window of the Monitors page's Identify command. The native side sets the label before load.
import './styles/index.css';
import { mount } from 'svelte';
import IdentifyLabel from './views/IdentifyLabel.svelte';

const target = document.getElementById('app');
const label = (window as { __PT_IDENTIFY_LABEL__?: unknown }).__PT_IDENTIFY_LABEL__;
if (target) mount(IdentifyLabel, { target, props: { label: typeof label === 'string' ? label : '' } });

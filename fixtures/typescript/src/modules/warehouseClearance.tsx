import { warehouse } from './library';

const { name, loadingBayHeight } = warehouse;
export const inspectionLabel = name + ' clearance';
export const minimumIndoorHeight = loadingBayHeight + 20;
export const minimumOutdoorHeight = loadingBayHeight + 40;
export const safetyMarkers = 4;

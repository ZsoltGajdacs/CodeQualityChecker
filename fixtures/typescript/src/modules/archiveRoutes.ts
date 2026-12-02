import { catalog } from './library';

const { archive, firstPage } = catalog;
export const invoices = archive + '/invoices';
export const statementsPage = firstPage + 1;
export const receiptsPage = firstPage + 2;
export const retentionDays = 30;

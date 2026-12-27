import { language, t } from './i18n.ts';

/** What a new report starts from: a page with its four usual sections. */
export const blank = () => `#primelayout 0.2

@meta
  title: ${t('Nuovo report')}
  lang: ${language().code}
  locale: ${language().locale}

@font bold
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans
  style: bold

@font body
  family: Inter, Segoe UI, Helvetica, Arial, DejaVu Sans, Liberation Sans

@style body
  font: body
  size: 9pt

@style ${t('piccolo')}
  font: body
  size: 7.5pt
  color: #6b7280

@style ${t('titolo')}
  font: bold
  size: 18pt
  role: h1

@page
  size: A4
  margin: 15mm

@band report-header h:20mm
  text at:0mm,2mm size:120mm,9mm style:${t('titolo')} | ${t('Nuovo report')}

@band detail h:6mm

@band report-footer h:12mm

@band page-footer h:8mm
  text at:90mm,3mm size:90mm,4mm style:${t('piccolo')} align:right | ${t('Pagina {number} di {total}', { number: '{{ page.number }}', total: '{{ page.total }}' })}
`;

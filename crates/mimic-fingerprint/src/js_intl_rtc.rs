pub fn intl_js() -> &'static str {
    r#"
if (typeof Intl !== 'undefined' && typeof Intl.DateTimeFormat === 'function') {
  const OrigDateTimeFormat = Intl.DateTimeFormat;
  const makeDtf = function(loc, opts) {
    try {
      return new OrigDateTimeFormat(loc, opts);
    } catch (_) {
      const copy = Object.assign({}, opts);
      delete copy.timeZone;
      return new OrigDateTimeFormat(loc, copy);
    }
  };
  const offsetFmt = makeDtf('en-US', { timeZone: C.timezone, timeZoneName: 'shortOffset' });
  const strFmt = makeDtf('en-US', {
    timeZone: C.timezone,
    weekday: 'short',
    month: 'short',
    day: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hourCycle: 'h23',
    timeZoneName: 'long'
  });

  function WrappedDateTimeFormat(locales, options) {
    const loc = locales === undefined ? C.locale : locales;
    const opts = options ? Object.assign({}, options) : {};
    if (!opts.timeZone) opts.timeZone = C.timezone;
    const instance = new OrigDateTimeFormat(loc, opts);
    Object.setPrototypeOf(instance, WrappedDateTimeFormat.prototype);
    return instance;
  }
  WrappedDateTimeFormat.prototype = Object.create(OrigDateTimeFormat.prototype);
  Object.defineProperty(WrappedDateTimeFormat.prototype, 'constructor', {
    value: WrappedDateTimeFormat,
    writable: true,
    enumerable: false,
    configurable: true
  });
  if (typeof OrigDateTimeFormat.supportedLocalesOf === 'function') {
    WrappedDateTimeFormat.supportedLocalesOf = markNative(function supportedLocalesOf(locales, options) {
      return OrigDateTimeFormat.supportedLocalesOf(locales, options);
    }, 'supportedLocalesOf');
  }
  Object.defineProperty(Intl, 'DateTimeFormat', {
    value: markNative(WrappedDateTimeFormat, 'DateTimeFormat'),
    writable: true,
    enumerable: false,
    configurable: true
  });

  function computeOffsetMinutes(date) {
    const ms = date.getTime();
    if (Number.isNaN(ms)) return NaN;
    const parts = offsetFmt.formatToParts(date);
    let tzStr = '';
    for (let i = 0; i < parts.length; i++) {
      if (parts[i].type === 'timeZoneName') { tzStr = parts[i].value; break; }
    }
    if (!tzStr || tzStr === 'GMT' || tzStr === 'UTC') return 0;
    const m = /^(?:GMT|UTC)([+-])(\d{1,2})(?::?(\d{2}))?$/.exec(tzStr);
    if (!m) return 0;
    const sign = m[1] === '+' ? -1 : 1;
    const total = sign * (parseInt(m[2], 10) * 60 + (m[3] ? parseInt(m[3], 10) : 0));
    return total === 0 ? 0 : total;
  }

  function formatGmtOffset(offsetMins) {
    const sign = offsetMins <= 0 ? '+' : '-';
    const abs = Math.abs(offsetMins);
    const hh = String(Math.floor(abs / 60)).padStart(2, '0');
    const mm = String(abs % 60).padStart(2, '0');
    return 'GMT' + sign + hh + mm;
  }

  function formatDateParts(date, includeDate) {
    if (Number.isNaN(date.getTime())) return 'Invalid Date';
    const parts = strFmt.formatToParts(date);
    const map = {};
    for (let i = 0; i < parts.length; i++) map[parts[i].type] = parts[i].value;
    const off = formatGmtOffset(computeOffsetMinutes(date));
    const timeStr = map.hour + ':' + map.minute + ':' + map.second + ' ' + off +
      (map.timeZoneName ? ' (' + map.timeZoneName + ')' : '');
    if (!includeDate) return timeStr;
    return map.weekday + ' ' + map.month + ' ' + map.day + ' ' + map.year + ' ' + timeStr;
  }

  function hasOpts(opts, kind) {
    if (!opts) return false;
    if (opts.dateStyle || opts.timeStyle) return true;
    const dk = ['weekday', 'era', 'year', 'month', 'day'];
    const tk = ['dayPeriod', 'hour', 'minute', 'second', 'fractionalSecondDigits', 'timeZoneName'];
    const keys = kind === 'date' ? dk : (kind === 'time' ? tk : dk.concat(tk));
    for (let i = 0; i < keys.length; i++) {
      if (opts[keys[i]] !== undefined) return true;
    }
    return false;
  }

  defineMethod(Date.prototype, 'getTimezoneOffset', 'getTimezoneOffset', function getTimezoneOffset() {
    return computeOffsetMinutes(this);
  });
  defineMethod(Date.prototype, 'toString', 'toString', function toString() {
    return formatDateParts(this, true);
  });
  defineMethod(Date.prototype, 'toTimeString', 'toTimeString', function toTimeString() {
    return formatDateParts(this, false);
  });
  defineMethod(Date.prototype, 'toLocaleString', 'toLocaleString', function toLocaleString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date';
    const loc = locales === undefined ? C.locale : locales;
    const opts = options ? Object.assign({}, options) : {};
    if (!opts.timeZone) opts.timeZone = C.timezone;
    if (!hasOpts(opts, 'all')) {
      opts.year = 'numeric'; opts.month = 'numeric'; opts.day = 'numeric';
      opts.hour = 'numeric'; opts.minute = 'numeric'; opts.second = 'numeric';
    }
    return makeDtf(loc, opts).format(this);
  });
  defineMethod(Date.prototype, 'toLocaleDateString', 'toLocaleDateString', function toLocaleDateString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date';
    const loc = locales === undefined ? C.locale : locales;
    const opts = options ? Object.assign({}, options) : {};
    if (!opts.timeZone) opts.timeZone = C.timezone;
    if (!hasOpts(opts, 'date')) { opts.year = 'numeric'; opts.month = 'numeric'; opts.day = 'numeric'; }
    return makeDtf(loc, opts).format(this);
  });
  defineMethod(Date.prototype, 'toLocaleTimeString', 'toLocaleTimeString', function toLocaleTimeString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date';
    const loc = locales === undefined ? C.locale : locales;
    const opts = options ? Object.assign({}, options) : {};
    if (!opts.timeZone) opts.timeZone = C.timezone;
    if (!hasOpts(opts, 'time')) { opts.hour = 'numeric'; opts.minute = 'numeric'; opts.second = 'numeric'; }
    return makeDtf(loc, opts).format(this);
  });
}
"#
}

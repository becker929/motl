// Syntax highlighting for every language in the MotL project. Each language
// is a list of [class, regex] rules; the first rule that matches at a
// position wins. Colors are for reading only: the compilers decide what is
// legal.
(function () {
  'use strict';

  const words = (list) => new RegExp('\\b(?:' + list.trim().split(/\s+/).join('|') + ')\\b', 'y');

  const MOTL_OPS = 'add subtract multiply negate divide divide_truncate divide_floor remainder modulo wrap_add wrap_subtract wrap_multiply bit_and bit_or bit_exclusive_or bit_not shift_left shift_right fused_multiply_add square_root sine cosine tangent hyperbolic_tangent exponential logarithm logarithm_10 power floor ceiling round absolute minimum maximum equal not_equal less less_or_equal greater greater_or_equal and or not length fill bytes_of is_some swap_elements copy_bytes print print_i64 print_u64 print_bool print_f32 print_f64 print_bytes print_error exit expect expect_equal trap write_standard_output file_open_read file_create file_open_under file_size file_read file_write file_close file_remove folder_list path_kind_of file_table_create file_table_create_file file_table_open_read file_table_write file_table_read file_table_close tcp_listen tcp_accept connection_read connection_write connection_close connection_abort listener_close clock_monotonic_nanoseconds sleep_milliseconds format_u64 argument_count argument_length argument_copy region_create region_take region_release queue_create queue_send queue_receive queue_release table_create table_put table_find table_release list_create list_add list_length list_shorten read_standard_input audio_open audio_record audio_write audio_late_blocks audio_close midi_open midi_receive midi_close';

  const LANGS = {
    motl: [
      ['com', /\/\/[^\n]*/y],
      ['str', /"(?:[^"\\\n]|\\.)*"?/y],
      ['num', /\b[0-9][A-Za-z0-9_.]*/y],
      ['kw', words('function takes returns fails let mutable set to if then else while do for in match when end break continue return fail true false none some public use struct choice constant view edit sink test convert truncate bitcast array slice optional of at from until otherwise failure else_if make as with realtime together queue recurses number is table list')],
      ['ty', words('i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool str file file_table listener connection region audio midi midi_message io_error file_error net_error format_error argument_error memory_error queue_error input_error audio_error midi_error path_kind')],
      ['op', words(MOTL_OPS)],
      ['fn', /\b[a-z][a-z0-9_]*(?=\()/y],
      // a name followed by its type or value: a label, a parameter, a field
      ['lb', /\b[a-z][a-z0-9_]*(?=:)/y],
      ['mk', /[(),:;.=_]/y],
    ],
    c: [
      ['com', /\/\*[\s\S]*?(?:\*\/|$)|\/\/[^\n]*/y],
      ['pre', /(?<=^[ \t]*)#[^\n]*/my],
      ['str', /"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?/y],
      ['num', /\b(?:0[xX][0-9a-fA-F]+|[0-9]+(?:\.[0-9]*)?(?:[eE][+-]?[0-9]+)?)[uUlLfF]*\b/y],
      ['kw', words('if else while for do switch case default break continue return goto static const extern inline typedef struct union enum sizeof volatile register')],
      ['ty', words('void bool char int short long signed unsigned float double size_t ssize_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t uintptr_t FILE')],
      ['op', /\bmotl_[A-Za-z0-9_]*/y],
      ['fn', /\b[A-Za-z_][A-Za-z0-9_]*(?=\s*\()/y],
    ],
    asm: [
      ['com', /(?:;|\/\/|@)[^\n]*/y],
      ['pre', /(?<=^[ \t]*)\.[A-Za-z_][^\n]*/my],
      ['fn', /^[A-Za-z_.$][A-Za-z0-9_.$]*:/my],
      ['kw', /(?<=^[ \t]+)[a-z][a-z0-9.]*/my],
      ['ty', /\b(?:[xwvqdsbh](?:[0-9]|[12][0-9]|3[01])|sp|xzr|wzr|lr|fp|pc)\b/y],
      ['num', /#?-?(?:0x[0-9a-fA-F]+|[0-9]+)\b/y],
      ['str', /"(?:[^"\\\n]|\\.)*"?/y],
    ],
    ocaml: [
      ['com', /\(\*[\s\S]*?(?:\*\)|$)/y],
      ['str', /"(?:[^"\\]|\\.)*"?|'(?:[^'\\\n]|\\.)'/y],
      ['num', /\b[0-9][0-9_]*(?:\.[0-9_]*)?(?:[eE][+-]?[0-9]+)?[lLn]?\b|\b0[xXoObB][0-9a-fA-F_]+[lLn]?\b/y],
      ['kw', words('let rec in and if then else match with function fun when type of module struct sig end open include begin try raise exception mutable for to downto do done while val external functor not mod land lor lxor lsl lsr asr assert lazy as private method object new inherit virtual constraint initializer')],
      ['ty', /\b[A-Z][A-Za-z0-9_']*/y],
      ['op', words('true false ref unit int string char bool float list option array bytes Some None')],
    ],
    rust: [
      ['com', /\/\*[\s\S]*?(?:\*\/|$)|\/\/[^\n]*/y],
      ['pre', /#!?\[[^\]\n]*\]?/y],
      ['str', /b?r#*"[\s\S]*?"#*|b?"(?:[^"\\]|\\.)*"?|b?'(?:[^'\\\n]|\\.)'/y],
      ['num', /\b[0-9][0-9_]*(?:\.[0-9_]+)?(?:[eE][+-]?[0-9]+)?(?:[iu](?:8|16|32|64|128|size)|f32|f64)?\b|\b0[xob][0-9a-fA-F_]+(?:[iu](?:8|16|32|64|128|size))?\b/y],
      ['kw', words('as break const continue crate else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while dyn true false')],
      ['ty', words('i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str String Vec Option Result Box HashMap HashSet BTreeMap Some None Ok Err')],
      ['op', /\b[a-z_][a-z0-9_]*!/y],
      ['ty', /\b[A-Z][A-Za-z0-9_]*/y],
      ['fn', /\b[a-z_][a-z0-9_]*(?=\s*\()/y],
    ],
    python: [
      ['com', /#[^\n]*/y],
      ['str', /[rbfu]{0,2}(?:"""[\s\S]*?(?:"""|$)|'''[\s\S]*?(?:'''|$)|"(?:[^"\\\n]|\\.)*"?|'(?:[^'\\\n]|\\.)*'?)/iy],
      ['pre', /@[A-Za-z_][A-Za-z0-9_.]*/y],
      ['num', /\b[0-9][0-9_]*(?:\.[0-9_]*)?(?:[eE][+-]?[0-9]+)?j?\b|\b0[xob][0-9a-fA-F_]+\b/y],
      ['kw', words('and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield None True False')],
      ['op', words('print len range open str int float dict list set tuple bool isinstance super self sorted enumerate zip map filter any all min max sum repr type object Exception')],
      ['fn', /\b[A-Za-z_][A-Za-z0-9_]*(?=\()/y],
    ],
    markdown: [
      ['com', /```[\s\S]*?(?:```|$)/y],
      ['kw', /^#{1,6} [^\n]*/my],
      ['str', /`[^`\n]+`/y],
      ['ty', /\*\*[^*\n]+\*\*/y],
      ['op', /\[[^\]\n]+\]\([^)\n]+\)/y],
      ['num', /(?<=^[ \t]*)(?:[-*+]|[0-9]+\.)(?= )/my],
      ['pre', /^\|[^\n]*/my],
    ],
    toml: [
      ['com', /#[^\n]*/y],
      ['kw', /^\[[^\]\n]*\]/my],
      ['ty', /^[A-Za-z0-9_.-]+(?=\s*=)/my],
      ['str', /"(?:[^"\\\n]|\\.)*"?/y],
      ['num', /\b[0-9][0-9_.]*\b|\btrue\b|\bfalse\b/y],
    ],
    dune: [
      ['com', /;[^\n]*/y],
      ['str', /"(?:[^"\\]|\\.)*"?/y],
      ['kw', /(?<=\()[a-z_][a-z0-9_.-]*/y],
      ['op', /:[a-z_]+/y],
    ],
    makefile: [
      ['com', /#[^\n]*/y],
      ['kw', /^[A-Za-z0-9_.%/-]+(?=\s*:)/my],
      ['pre', /^\.[A-Z]+/my],
      ['op', /\$\([^)\n]*\)|\$[@<^*?]/y],
      ['str', /"(?:[^"\\\n]|\\.)*"?|'[^'\n]*'?/y],
    ],
    json: [
      ['ty', /"(?:[^"\\\n]|\\.)*"(?=\s*:)/y],
      ['str', /"(?:[^"\\\n]|\\.)*"?/y],
      ['num', /-?\b[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?\b/y],
      ['kw', words('true false null')],
    ],
    shell: [
      ['com', /#[^\n]*/y],
      ['str', /"(?:[^"\\]|\\.)*"?|'[^']*'?/y],
      ['op', /\$\{[^}\n]*\}|\$[A-Za-z_][A-Za-z0-9_]*|\$[0-9@#?$!*]/y],
      ['kw', words('if then else elif fi for while until do done case esac in function return exit local export set cd echo')],
    ],
    text: [],
  };

  function languageOf(path) {
    const name = (path || '').split('/').pop();
    if (name === 'Makefile' || name.endsWith('.mk')) return 'makefile';
    if (name === 'dune' || name === 'dune-project' || name.endsWith('.opam')) return 'dune';
    const ext = name.includes('.') ? name.split('.').pop().toLowerCase() : '';
    return ({
      motl: 'motl', c: 'c', h: 'c', s: 'asm', asm: 'asm', ml: 'ocaml', mli: 'ocaml', mll: 'ocaml', mly: 'ocaml',
      rs: 'rust', py: 'python', md: 'markdown', toml: 'toml', json: 'json', sh: 'shell', bash: 'shell', zsh: 'shell',
      lock: 'toml',
    })[ext] || 'text';
  }

  const esc = (s) => s.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));

  // SPEC.md section 3: each MotL mark has one job. The IDE names it on hover.
  const MARK_ROLES = {
    '(': 'the arguments of a call begin', ')': 'the arguments of a call end', ',': 'the next item',
    ':': 'its type or value follows', ';': 'the statement ends', '.': 'a part: field, variant or module item',
    '=': 'the first value of a new name', '_': 'a value that is not kept',
  };

  // In a view of MotL code (SPEC.md section 4.1), every `step` spaces of
  // indentation is one depth. Each is drawn as a rail, and hovering it shows
  // the depth.
  function rails(spaces, step) {
    let html = '';
    let k = 0;
    // Past depth 3 the rails darken: deep code looks heavy (SPEC.md section 17).
    for (; k + step <= spaces.length; k += step) {
      const depth = k / step + 1;
      html += '<span class="rail' + (depth > 3 ? ' deep' : '') + '" title="depth ' + depth + '">' + ' '.repeat(step) + '</span>';
    }
    return html + spaces.slice(k);
  }

  // MotL strings: escapes get their own color.
  function motlString(text) {
    return text.split(/(\\u\{[^}"]*\}?|\\.)/).map((part, i) => i % 2 ? '<span class="esc">' + esc(part) + '</span>' : esc(part)).join('');
  }

  function highlight(text, lang, indent) {
    const step = indent || 4;
    const rules = LANGS[lang] || [];
    if (!rules.length || text.length > 400000) return esc(text);
    let html = '';
    let plain = '';
    let pos = 0;
    const n = text.length;
    outer: while (pos < n) {
      const ch = text.charCodeAt(pos);
      if (lang === 'motl' && ch === 32 && (pos === 0 || text[pos - 1] === '\n')) {
        let end = pos;
        while (text[end] === ' ') end++;
        if (plain) { html += esc(plain); plain = ''; }
        html += rails(text.slice(pos, end), step);
        pos = end;
        continue;
      }
      // Most characters start no token; skip them quickly.
      if (ch === 32 || ch === 10) { plain += text[pos++]; continue; }
      for (const [cls, re] of rules) {
        re.lastIndex = pos;
        const m = re.exec(text);
        if (m && m[0].length) {
          if (plain) { html += esc(plain); plain = ''; }
          const body = (lang === 'motl' && cls === 'str') ? motlString(m[0]) : esc(m[0]);
          const title = cls === 'mk' ? ' title="' + MARK_ROLES[m[0]] + '"' : '';
          html += '<span class="' + cls + '"' + title + '>' + body + '</span>';
          pos += m[0].length;
          continue outer;
        }
      }
      // Not a token: consume a whole word at once, so a rule can't match inside it.
      const word = /[A-Za-z0-9_]+/y;
      word.lastIndex = pos;
      const w = word.exec(text);
      const take = w ? w[0].length : 1;
      plain += text.substr(pos, take);
      pos += take;
    }
    return html + esc(plain);
  }

  window.MotLHighlight = { highlight, languageOf, languages: Object.keys(LANGS) };
})();

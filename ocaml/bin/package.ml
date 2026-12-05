(* SPEC sections 1 and 12: loading a single file or a package (motl.toml
   and the modules under src/). *)

open Diag

let read_file path = try Some (In_channel.with_open_bin path In_channel.input_all) with Sys_error _ -> None

(* The ident pattern of SPEC section 3. *)
let is_ident s =
  let n = String.length s in
  n >= 2 && n <= 31
  && s.[0] >= 'a' && s.[0] <= 'z'
  && String.for_all (fun c -> (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c = '_') s
  && s.[n - 1] <> '_'
  &&
  let ok = ref true in
  String.iteri (fun i c -> if c = '_' && i + 1 < n && s.[i + 1] = '_' then ok := false) s;
  !ok

(* Lexes and parses one file. *)
let parse_source bytes =
  let src = Source.load bytes in
  let toks = Lexer.tokenize src in
  (src, Parser.parse src toks)

let make_module ~mpath ~file ~line_path (src : Source.t) ast : Prog.modinfo =
  { mpath; file; line_path; end_pos = src.end_pos; ast; use_names = []; items = Hashtbl.create 16; order = [] }

exception Unreadable

let single path : Prog.t =
  Words.single := true;
  let bytes = match read_file path with Some b -> b | None -> raise Unreadable in
  current_file := "";
  let src, ast = parse_source bytes in
  { modules = [ make_module ~mpath:"main" ~file:"" ~line_path:path src ast ]; single = true;
    structs = Hashtbl.create 16; enums = Hashtbl.create 16; tests = [] }

type kind = Program | Library

(* The lexicons value, SPEC section 12.1: [] or ["a", "b"]. *)
let read_lexicons value (vpos : pos) =
  let n = String.length value in
  let bad () = fail "bad_config.lexicons" vpos [] in
  if n < 2 || value.[0] <> '[' || value.[n - 1] <> ']' then bad ();
  let lower c = c >= 'a' && c <= 'z' in
  let name_char c = lower c || (c >= '0' && c <= '9') in
  (* (start, name) of each entry *)
  let rec entries k acc =
    if value.[k] <> '"' then bad ();
    let s = k + 1 in
    let e = ref s in
    while !e < n - 1 && name_char value.[!e] do incr e done;
    if !e = s || (not (lower value.[s])) || value.[!e] <> '"' then bad ();
    let acc = (s, String.sub value s (!e - s)) :: acc in
    let k = !e + 1 in
    if k = n - 1 then List.rev acc
    else if k + 1 < n && value.[k] = ',' && value.[k + 1] = ' ' then entries (k + 2) acc
    else bad ()
  in
  let list = if n = 2 then [] else entries 1 [] in
  let seen = Hashtbl.create 4 in
  List.iter
    (fun (s, lex) ->
      let at = { vpos with col = vpos.col + s - 1 } in
      match Words.lexicon_index lex with
      | None -> fail "bad_config.unknown_lexicon" at [ ("lexicon", lex) ]
      | Some i ->
        if Hashtbl.mem seen lex then fail "bad_config.duplicate_lexicon" at [ ("lexicon", lex) ];
        Hashtbl.replace seen lex ();
        Words.used.(i) <- true)
    list

(* glossary.txt, SPEC section 12.3. *)
let read_glossary dir =
  match read_file (Filename.concat dir "glossary.txt") with
  | None -> ()
  | Some bytes ->
    current_file := "glossary.txt";
    let src = Source.load bytes in
    Array.iteri
      (fun i cp ->
        if cp = 0x09 then fail "bad_whitespace.tab" src.pos.(i) []
        else if cp = 0x0d then fail "bad_whitespace.carriage_return" src.pos.(i) [])
      src.cps;
    let defined = Hashtbl.create 16 in
    List.iteri
      (fun i l ->
        let line = i + 1 in
        let at = { line; col = 1 } in
        let n = String.length l in
        if n = 0 || l.[0] = '#' then ()
        else begin
          let w = ref 0 in
          while !w < n && ((l.[!w] >= 'a' && l.[!w] <= 'z') || (l.[!w] >= '0' && l.[!w] <= '9')) do incr w done;
          let w = !w in
          if w = 0 || w > 31 || l.[0] < 'a' || l.[0] > 'z' || w + 2 >= n || l.[w] <> ':' || l.[w + 1] <> ' ' || l.[w + 2] = ' '
          then fail "bad_config.glossary_line" at [];
          let word = String.sub l 0 w in
          (match Words.lexicon_of word with
           | Some x -> fail "bad_config.glossary_known" at [ ("word", word); ("lexicon", Lexicon_data.names.(x)) ]
           | None -> ());
          (match Hashtbl.find_opt defined word with
           | Some first -> fail "bad_config.glossary_duplicate" at [ ("word", word); ("line", string_of_int first) ]
           | None -> ());
          Hashtbl.replace defined word line;
          Hashtbl.replace Words.glossary word ()
        end)
      (String.split_on_char '\n' bytes)

(* unknown_word for the package name or a module name. *)
let check_words name pos = match Words.check name with Some (k, vars) -> fail k pos vars | None -> ()

(* SPEC section 12.1. Returns the kind. *)
let read_toml dir ~build : kind * string * pos =
  current_file := "motl.toml";
  let start = { line = 1; col = 1 } in
  let bytes = match read_file (Filename.concat dir "motl.toml") with Some b -> b | None -> fail "bad_config.missing" start [] in
  let src = Source.load bytes in
  Array.iteri
    (fun i cp ->
      if cp = 0x09 then fail "bad_whitespace.tab" src.pos.(i) []
      else if cp = 0x0d then fail "bad_whitespace.carriage_return" src.pos.(i) [])
    src.cps;
  let lines = String.split_on_char '\n' bytes in
  let keys = [| "name"; "kind"; "stack_budget"; "lexicons" |] in
  let name = ref "" in
  let name_pos = ref start in
  let next = ref 0 in
  let kind = ref Program in
  let kind_pos = ref start in
  List.iteri
    (fun i l ->
      let lineno = i + 1 in
      let at col = { line = lineno; col } in
      if l = "" || l.[0] = '#' then ()
      else begin
        let key, value =
          match String.index_opt l ' ' with
          | Some sp
            when sp > 0
                 && (not (String.contains (String.sub l 0 sp) '='))
                 && String.length l > sp + 3
                 && String.sub l sp 3 = " = "
                 && l.[sp + 3] <> ' ' -> (String.sub l 0 sp, String.sub l (sp + 3) (String.length l - sp - 3))
          | _ -> fail "bad_config.line" (at 1) []
        in
        let vpos = at (String.length key + 4) in
        if not (Array.mem key keys) then fail "bad_config.unknown_key" (at 1) [ ("key", key) ];
        if !next >= 4 then fail "bad_config.line" (at 1) [];
        if key <> keys.(!next) then fail "bad_config.order" (at 1) [ ("key", key); ("expected_key", keys.(!next)) ];
        incr next;
        let quoted v = String.length v >= 2 && v.[0] = '"' && v.[String.length v - 1] = '"' in
        let inner v = String.sub v 1 (String.length v - 2) in
        match key with
        | "name" ->
          if not (quoted value && is_ident (inner value)) then fail "bad_config.name" vpos [];
          name := inner value;
          name_pos := { vpos with col = vpos.col + 1 }
        | "lexicons" -> read_lexicons value vpos
        | "kind" ->
          kind_pos := vpos;
          if value = "\"program\"" then kind := Program
          else if value = "\"library\"" then kind := Library
          else fail "bad_config.kind" vpos []
        | _ ->
          let digits = String.length value > 0 && String.for_all (fun c -> c >= '0' && c <= '9') value && value.[0] <> '0' in
          let ok =
            digits && String.length value <= 9
            && let v = int_of_string value in
               v >= 4096 && v <= 67108864
          in
          if not ok then fail "bad_config.budget" vpos []
      end)
    lines;
  if !next < 4 then fail "bad_config.missing_key" src.end_pos [ ("expected_key", keys.(!next)) ];
  if build && !kind = Library then fail "bad_config.library_build" !kind_pos [];
  (!kind, !name, !name_pos)

(* Every .motl file under src/, as (path relative to the package, module path parts). *)
let discover dir =
  let rec walk rel acc =
    let full = Filename.concat dir rel in
    let entries = try Sys.readdir full with Sys_error _ -> [||] in
    Array.sort compare entries;
    Array.fold_left
      (fun acc e ->
        let r = rel ^ "/" ^ e in
        let f = Filename.concat dir r in
        if Sys.is_directory f then walk r acc
        else if Filename.check_suffix e ".motl" then r :: acc
        else acc)
      acc entries
  in
  let files = if Sys.file_exists (Filename.concat dir "src") then walk "src" [] else [] in
  List.map
    (fun r ->
      let under = String.sub r 4 (String.length r - 4 - 5) in
      (r, String.split_on_char '/' under))
    files

let package dir ~build : Prog.t * kind =
  let kind, name, name_pos = read_toml dir ~build in
  read_glossary dir;
  current_file := "motl.toml";
  check_words name name_pos;
  let files = discover dir in
  let files = List.sort (fun (_, a) (_, b) -> compare (String.concat "." a) (String.concat "." b)) files in
  List.iter
    (fun (r, parts) ->
      match List.find_opt (fun p -> (not (is_ident p)) || List.mem p Lexer.keywords) parts with
      | Some bad ->
        current_file := r;
        fail "bad_module_name" { line = 1; col = 1 } [ ("part", bad) ]
      | None ->
        current_file := r;
        List.iter (fun part -> check_words part { line = 1; col = 1 }) parts)
    files;
  let joined r = if String.ends_with ~suffix:"/" dir then dir ^ r else dir ^ "/" ^ r in
  let modules =
    List.map
      (fun (r, parts) ->
        current_file := r;
        let bytes = match read_file (Filename.concat dir r) with Some b -> b | None -> raise Unreadable in
        let src, ast = parse_source bytes in
        make_module ~mpath:(String.concat "." parts) ~file:r ~line_path:(joined r) src ast)
      files
  in
  ({ modules; single = false; structs = Hashtbl.create 16; enums = Hashtbl.create 16; tests = [] }, kind)

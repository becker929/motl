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
  let bytes = match read_file path with Some b -> b | None -> raise Unreadable in
  current_file := "";
  let src, ast = parse_source bytes in
  { modules = [ make_module ~mpath:"main" ~file:"" ~line_path:path src ast ]; single = true;
    structs = Hashtbl.create 16; enums = Hashtbl.create 16; tests = [] }

type kind = Program | Library

(* SPEC section 12.1. Returns the kind. *)
let read_toml dir ~build : kind =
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
  let keys = [| "name"; "kind"; "stack_budget" |] in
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
        if !next >= 3 then fail "bad_config.line" (at 1) [];
        if key <> keys.(!next) then fail "bad_config.order" (at 1) [ ("key", key); ("expected_key", keys.(!next)) ];
        incr next;
        let quoted v = String.length v >= 2 && v.[0] = '"' && v.[String.length v - 1] = '"' in
        let inner v = String.sub v 1 (String.length v - 2) in
        match key with
        | "name" -> if not (quoted value && is_ident (inner value)) then fail "bad_config.name" vpos []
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
  if !next < 3 then fail "bad_config.missing_key" src.end_pos [ ("expected_key", keys.(!next)) ];
  if build && !kind = Library then fail "bad_config.library_build" !kind_pos [];
  !kind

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
  let kind = read_toml dir ~build in
  let files = discover dir in
  let files = List.sort (fun (_, a) (_, b) -> compare (String.concat "." a) (String.concat "." b)) files in
  List.iter
    (fun (r, parts) ->
      match List.find_opt (fun p -> (not (is_ident p)) || List.mem p Lexer.keywords) parts with
      | Some bad ->
        current_file := r;
        fail "bad_module_name" { line = 1; col = 1 } [ ("part", bad) ]
      | None -> ())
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

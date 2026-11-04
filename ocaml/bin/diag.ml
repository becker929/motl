(* Positions, and the single compile error a run reports. The text of every
   error comes from the MESSAGES.md templates in [Templates]. *)

type pos = { line : int; col : int }

(* code, position, message, help *)
exception Error of string * pos * string * string

(* The error code of a template key: [syntax.*] is syntax_error, every
   other key is its code, optionally followed by [.variant]. *)
let code_of_key key =
  if String.starts_with ~prefix:"syntax." key then "syntax_error"
  else match String.index_opt key '.' with Some i -> String.sub key 0 i | None -> key

(* Replaces each ${name} with its value from [vars]. *)
let render template vars =
  let b = Buffer.create (String.length template + 32) in
  let n = String.length template in
  let rec go i =
    if i >= n then ()
    else if template.[i] = '$' && i + 1 < n && template.[i + 1] = '{' then begin
      let j = String.index_from template i '}' in
      let name = String.sub template (i + 2) (j - i - 2) in
      (match List.assoc_opt name vars with
       | Some v -> Buffer.add_string b v
       | None -> failwith ("no value for ${" ^ name ^ "} in: " ^ template));
      go (j + 1)
    end
    else (Buffer.add_char b template.[i]; go (i + 1))
  in
  go 0;
  Buffer.contents b

(* [keyword] selects the keyword help line for entries marked (name). *)
let make ?(keyword = false) key vars =
  let name_rule, m, h =
    match List.assoc_opt key Templates.table with
    | Some e -> e
    | None -> failwith ("no message template " ^ key)
  in
  let h = if name_rule && keyword then Templates.keyword_help else h in
  (code_of_key key, render m vars, render h vars)

let fail ?keyword key pos vars =
  let code, m, h = make ?keyword key vars in
  raise (Error (code, pos, m, h))

(* Value formats of MESSAGES.md section 3. *)
let code_point cp = Printf.sprintf "U+%04X" cp
let hex cp = Printf.sprintf "%x" cp
let ticked s = "`" ^ s ^ "`"
let count n = match n with 0 -> "no arguments" | 1 -> "1 argument" | n -> string_of_int n ^ " arguments"

let utf8_of cp =
  let b = Buffer.create 4 in
  Buffer.add_utf_8_uchar b (Uchar.of_int cp);
  Buffer.contents b

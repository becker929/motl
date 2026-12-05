(* SPEC section 7.5: names made of words. *)

let single = ref false
let used = Array.make (Array.length Lexicon_data.names) false
let glossary : (string, unit) Hashtbl.t = Hashtbl.create 16

(* The lexicon a word is in (an index into [Lexicon_data.names]). *)
let lexicon_of w =
  let a = Lexicon_data.words in
  let rec go lo hi =
    if lo >= hi then None
    else
      let mid = (lo + hi) / 2 in
      let k, l = a.(mid) in
      let c = compare w k in
      if c = 0 then Some l else if c < 0 then go lo mid else go (mid + 1) hi
  in
  go 0 (Array.length a)

let lexicon_index name =
  let r = ref None in
  Array.iteri (fun i n -> if i > 0 && n = name then r := Some i) Lexicon_data.names;
  !r

let all_digits s = s <> "" && String.for_all (fun c -> c >= '0' && c <= '9') s
let one_letter_repeated s = String.length s >= 2 && s.[0] >= 'a' && s.[0] <= 'z' && String.for_all (fun c -> c = s.[0]) s

(* None if [name] is made of words; otherwise the unknown_word key and its
   values, for the first part that isn't a word. *)
let check name : (string * (string * string) list) option =
  let ok part =
    all_digits part
    ||
    match lexicon_of part with
    | Some l -> l = 0 || !single || used.(l)
    | None -> (not !single) && Hashtbl.mem glossary part
  in
  match List.find_opt (fun p -> not (ok p)) (String.split_on_char '_' name) with
  | None -> None
  | Some part -> (
    match lexicon_of part with
    | Some l -> Some ("unknown_word.lexicon", [ ("word", part); ("lexicon", Lexicon_data.names.(l)) ])
    | None ->
      if one_letter_repeated part then Some ("unknown_word.repeated", [ ("word", part) ])
      else if !single then Some ("unknown_word.file", [ ("word", part) ])
      else Some ("unknown_word.package", [ ("word", part) ]))

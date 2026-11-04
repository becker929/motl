(* SPEC section 2: file checks. Produces the source as an array of code
   points together with the position of each one. *)

open Diag

type t = {
  cps : int array;  (* code points *)
  pos : pos array;  (* position of each code point *)
  end_pos : pos;    (* position of the last character, 1:1 if empty *)
}

let start = { line = 1; col = 1 }

(* The slice-1 reduced NFC check. *)
let is_combining cp = cp >= 0x300 && cp <= 0x36f

let decode_utf8 (s : string) : int array option =
  let n = String.length s in
  let out = ref [] in
  let rec go i =
    if i >= n then true
    else
      let d = String.get_utf_8_uchar s i in
      if not (Uchar.utf_decode_is_valid d) then false
      else begin
        out := Uchar.to_int (Uchar.utf_decode_uchar d) :: !out;
        go (i + Uchar.utf_decode_length d)
      end
  in
  if go 0 then Some (Array.of_list (List.rev !out)) else None

let positions cps =
  let line = ref 1 and col = ref 1 in
  Array.map
    (fun cp ->
      let p = { line = !line; col = !col } in
      if cp = 0x0a then begin incr line; col := 1 end else incr col;
      p)
    cps

let load (bytes : string) : t =
  let cps =
    match decode_utf8 bytes with
    | Some c -> c
    | None -> fail "not_utf8" start []
  in
  (match Array.find_opt is_combining cps with
   | Some cp -> fail "not_nfc" start [ ("U", code_point cp) ]
   | None -> ());
  let pos = positions cps in
  let n = Array.length cps in
  let end_pos = if n = 0 then start else pos.(n - 1) in
  if n > 0 && cps.(n - 1) <> 0x0a then fail "bad_whitespace.final_newline" end_pos [];
  for i = 0 to n - 2 do
    if cps.(i) = 0x20 && cps.(i + 1) = 0x0a then fail "bad_whitespace.trailing_space" pos.(i) []
  done;
  { cps; pos; end_pos }

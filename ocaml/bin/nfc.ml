(* SPEC section 2.1: full NFC (UAX #15) over the tables in [Nfc_data]. *)

(* Bisection over a sorted array by a key. *)
let find (arr : 'a array) (key : 'a -> 'k) (k : 'k) : 'a option =
  let rec go lo hi =
    if lo >= hi then None
    else
      let mid = (lo + hi) / 2 in
      let c = compare (key arr.(mid)) k in
      if c = 0 then Some arr.(mid) else if c < 0 then go (mid + 1) hi else go lo mid
  in
  go 0 (Array.length arr)

let ccc cp = match find Nfc_data.ccc fst cp with Some (_, c) -> c | None -> 0

(* Hangul, SPEC section 2.1 (Unicode section 3.12). *)
let s_base = 0xAC00
let l_base = 0x1100
let v_base = 0x1161
let t_base = 0x11A7
let l_count = 19
let v_count = 21
let t_count = 28
let n_count = v_count * t_count
let s_count = l_count * n_count

let rec decompose (acc : int list) cp : int list =
  if cp >= s_base && cp < s_base + s_count then begin
    let s = cp - s_base in
    let l = l_base + (s / n_count) and v = v_base + (s mod n_count / t_count) and t = t_base + (s mod t_count) in
    let acc = v :: l :: acc in
    if t <> t_base then t :: acc else acc
  end
  else
    match find Nfc_data.decompositions fst cp with
    | Some (_, parts) -> Array.fold_left decompose acc parts
    | None -> cp :: acc

let compose_pair a b : int option =
  if a >= l_base && a < l_base + l_count && b >= v_base && b < v_base + v_count then
    Some (s_base + (((a - l_base) * v_count) + (b - v_base)) * t_count)
  else if a >= s_base && a < s_base + s_count && (a - s_base) mod t_count = 0 && b > t_base
          && b < t_base + t_count
  then Some (a + (b - t_base))
  else
    match find Nfc_data.compositions (fun (x, y, _) -> (x, y)) (a, b) with
    | Some (_, _, c) -> Some c
    | None -> None

let normalize (cps : int array) : int array =
  (* 1. full decomposition *)
  let d = Array.of_list (List.rev (Array.fold_left decompose [] cps)) in
  (* 2. canonical ordering: stable sort of each run of nonzero classes *)
  let n = Array.length d in
  let i = ref 0 in
  while !i < n do
    if ccc d.(!i) = 0 then incr i
    else begin
      let j = ref !i in
      while !j < n && ccc d.(!j) <> 0 do incr j done;
      let run = Array.sub d !i (!j - !i) in
      let sorted = List.stable_sort (fun a b -> compare (ccc a) (ccc b)) (Array.to_list run) in
      List.iteri (fun k c -> d.(!i + k) <- c) sorted;
      i := !j
    end
  done;
  (* 3. canonical composition *)
  let out = Array.make n 0 in
  let len = ref 0 in
  let starter = ref (-1) in (* index in [out] of the last starter *)
  let last_class = ref 0 in (* class of the last code point after the starter *)
  for k = 0 to n - 1 do
    let c = d.(k) in
    let cc = ccc c in
    let composed =
      if !starter >= 0 && (!len = !starter + 1 || (!last_class <> 0 && !last_class < cc)) then
        match compose_pair out.(!starter) c with
        | Some comp -> out.(!starter) <- comp; true
        | None -> false
      else false
    in
    if not composed then begin
      out.(!len) <- c;
      incr len;
      if cc = 0 then begin starter := !len - 1; last_class := 0 end else last_class := cc
    end
  done;
  Array.sub out 0 !len

(* The index of the code point bad_string.not_nfc names, if [cps] is not NFC. *)
let first_change (cps : int array) : int option =
  let nf = normalize cps in
  if nf = cps then None
  else begin
    let n = Array.length cps in
    let rec go i = if i >= n then n - 1 else if i >= Array.length nf || nf.(i) <> cps.(i) then i else go (i + 1) in
    let d = go 0 in
    (* MESSAGES.md bad_string.not_nfc: the first code point at or after the
       difference whose combining class isn't 0, else the one there *)
    let rec mark i = if i >= n then d else if ccc cps.(i) <> 0 then i else mark (i + 1) in
    Some (mark d)
  end

let is_nfc cps = normalize cps = cps

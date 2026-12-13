; Q15 reduction composition, mathematical reference only.
; State contains unsaturated sum and term count. Combine only if both input
; states satisfy the product-bound invariant and combined count <= 65536.
; This does not establish provenance or disjointness of chunk inputs.
(set-logic QF_LIA)
(declare-const na Int)
(declare-const nb Int)
(declare-const nc Int)
(declare-const sa Int)
(declare-const sb Int)
(declare-const sc Int)
(define-fun valid ((n Int) (s Int)) Bool
  (and (<= 0 n) (<= n 65536) (<= (* (- 1073709056) n) s) (<= s (* 1073741824 n))))
(define-fun admit ((n Int) (s Int) (m Int) (t Int)) Bool
  (and (valid n s) (valid m t) (<= (+ n m) 65536)))
(define-fun count ((n Int) (s Int) (m Int) (t Int)) Int (ite (admit n s m t) (+ n m) n))
(define-fun total ((n Int) (s Int) (m Int) (t Int)) Int (ite (admit n s m t) (+ s t) s))
(define-fun fit48 ((s Int)) Bool (and (<= (- 140737488355328) s) (<= s 140737488355327)))
(define-fun clip ((s Int)) Int (ite (< s (- 32768)) (- 32768) (ite (> s 32767) 32767 s)))
(define-fun finish ((s Int)) Int (clip (ite (< s 0) (- (div (- s) 32768)) (div s 32768))))
; 1 consistency
(check-sat)
; 2 combined state satisfies invariant
(push)(assert (admit na sa nb sb))(assert (not (valid (count na sa nb sb) (total na sa nb sb))))(check-sat)(pop)
; 3 safe narrow widths
(push)(assert (admit na sa nb sb))(assert (not (and (fit48 (total na sa nb sb)) (<= 0 (count na sa nb sb)) (<= (count na sa nb sb) 131071))))(check-sat)(pop)
; 4 failure atomicity
(push)(assert (not (admit na sa nb sb)))(assert (or (not (= (count na sa nb sb) na)) (not (= (total na sa nb sb) sa))))(check-sat)(pop)
; 5 commutativity of accepted merge
(push)(assert (admit na sa nb sb))(assert (or (not (admit nb sb na sa)) (not (= (count na sa nb sb) (count nb sb na sa))) (not (= (total na sa nb sb) (total nb sb na sa)))))(check-sat)(pop)
; 6 empty identity
(push)(assert (valid na sa))(assert (or (not (admit na sa 0 0)) (not (= (count na sa 0 0) na)) (not (= (total na sa 0 0) sa))))(check-sat)(pop)
; 7 both parenthesizations admitted under valid total count
(push)(assert (and (valid na sa) (valid nb sb) (valid nc sc) (<= (+ na nb nc) 65536)))
(assert (not (and (admit na sa nb sb) (admit nb sb nc sc) (admit (+ na nb) (+ sa sb) nc sc) (admit na sa (+ nb nc) (+ sb sc)))))(check-sat)(pop)
; 8 associative final state and finish (nonempty)
(push)(assert (and (valid na sa) (valid nb sb) (valid nc sc) (<= 1 (+ na nb nc)) (<= (+ na nb nc) 65536)))
(assert (or (not (= (count (count na sa nb sb) (total na sa nb sb) nc sc) (count na sa (count nb sb nc sc) (total nb sb nc sc)))) (not (= (total (count na sa nb sb) (total na sa nb sb) nc sc) (total na sa (count nb sb nc sc) (total nb sb nc sc)))) (not (= (finish (total (count na sa nb sb) (total na sa nb sb) nc sc)) (finish (total na sa (count nb sb nc sc) (total nb sb nc sc)))))))(check-sat)(pop)
; 9 omitted capacity check produces invalid state
(push)(assert (and (= na 65536) (= nb 1) (valid na sa) (valid nb sb)))(assert (not (valid (+ na nb) (+ sa sb))))(check-sat)(pop)
; 10 lost count is observable on two nonempty chunks
(push)(assert (admit na sa nb sb))(assert (> nb 0))(assert (not (= na (count na sa nb sb))))(check-sat)(pop)
; 11 early finish destroys cancellation of opposite-signed products
(push)(assert (and (= na 1) (= nb 1) (= sa 1073741824) (= sb (- 1073709056))))(assert (admit na sa nb sb))(assert (not (= (finish (+ sa sb)) (clip (+ (finish sa) (finish sb))))))(check-sat)(pop)
; 12 max legal positive sum remains representable after merging two chunks
(push)(assert (and (= na 32768) (= nb 32768) (= sa (* na 1073741824)) (= sb (* nb 1073741824))))(assert (admit na sa nb sb))(assert (= (total na sa nb sb) 70368744177664))(check-sat)(pop)

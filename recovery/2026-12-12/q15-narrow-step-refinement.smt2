; Q15 narrow accumulator step: fixed-width implementation vs 64-bit reference.
; Abstract invariant assumes sum is within global legal Q15 bounds, and count <= 65536.
; Product bound is independently justified by signed i16 multiplication.
(set-logic QF_BV)
(declare-const s (_ BitVec 48))
(declare-const p (_ BitVec 32))
(declare-const n (_ BitVec 17))
(define-fun sum64 () (_ BitVec 64) ((_ sign_extend 16) s))
(define-fun prod64 () (_ BitVec 64) ((_ sign_extend 32) p))
(define-fun n64 () (_ BitVec 64) ((_ zero_extend 47) n))
; Conservative global bound: +/- 2^46 (includes exact reachable endpoints).
(define-fun domain () Bool (and (bvsge sum64 (bvneg (_ bv70368744177664 64))) (bvsle sum64 (_ bv70368744177664 64)) (bvsge prod64 (bvneg (_ bv1073709056 64))) (bvsle prod64 (_ bv1073741824 64)) (bvule n (_ bv65536 17))))
(define-fun admit () Bool (bvult n (_ bv65536 17)))
(define-fun ns () (_ BitVec 48) (ite admit (bvadd s ((_ sign_extend 16) p)) s))
(define-fun nn () (_ BitVec 17) (ite admit (bvadd n (_ bv1 17)) n))
(define-fun refsum () (_ BitVec 64) (ite admit (bvadd sum64 prod64) sum64))
(define-fun refcount () (_ BitVec 64) (ite admit (bvadd n64 (_ bv1 64)) n64))
(assert domain)
(check-sat)
(push) (assert (not (= ((_ sign_extend 16) ns) refsum))) (check-sat) (pop)
(push) (assert (not (= ((_ zero_extend 47) nn) refcount))) (check-sat) (pop)
(push) (assert (bvugt nn (_ bv65536 17))) (check-sat) (pop)
(push) (assert (and (not admit) (or (not (= ns s)) (not (= nn n))))) (check-sat) (pop)
; Witness for omission of sign extension on negative product.
(push) (assert (and admit (bvslt p (_ bv0 32)) (not (= ((_ sign_extend 16) (bvadd s ((_ zero_extend 16) p))) refsum)))) (check-sat) (pop)
; Witness for 16-bit count wrap.
(push) (assert (= n (_ bv65535 17))) (assert (not (= ((_ zero_extend 48) (bvadd ((_ extract 15 0) n) (_ bv1 16))) refcount))) (check-sat) (pop)
; Witness for admitting the step after capacity.
(push) (assert (= n (_ bv65536 17))) (assert (not (= (bvadd n (_ bv1 17)) nn))) (check-sat) (pop)

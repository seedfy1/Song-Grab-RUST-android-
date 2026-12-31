//! 档位语义：只消费上游 `QualityDto` 候选做选择 / 回退判定，
//! 不复制 Go 包的档位阶梯（《指导》140 行注意）。

use crate::l0::dto::QualityDto;
use crate::l0::error::{AppError, ErrorCode};

/// 在给定候选里取码率最高者；不自行编排档位阶梯。
pub fn preferred(candidates: &[QualityDto]) -> Option<&QualityDto> {
    candidates
        .iter()
        .filter(|q| q.bitrate.is_some())
        .max_by_key(|q| q.bitrate.unwrap_or(0))
}

/// 空候选 / 全无码率 → 登记为未找到，不补造档位。
pub fn select(candidates: &[QualityDto]) -> Result<&QualityDto, AppError> {
    preferred(candidates)
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "没有可用档位候选"))
}

/// 是否满足请求的最低码率；请求值为 0 表示原始音质、不做限制。
pub fn meets_floor(candidate: &QualityDto, min_bitrate: Option<u32>) -> bool {
    match (min_bitrate, candidate.bitrate) {
        (None, _) | (Some(0), _) => true,
        (Some(min), Some(actual)) => actual >= min,
        (Some(_), None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(format: &str, bitrate: Option<u32>) -> QualityDto {
        QualityDto {
            format: format.to_owned(),
            bitrate,
            sample_rate: Some(44100),
            channels: Some(2),
        }
    }

    #[test]
    fn picks_highest_bitrate_from_given_candidates() {
        let list = [q("m4a", Some(128)), q("flac", Some(320))];
        assert_eq!(preferred(&list).map(|x| x.format.as_str()), Some("flac"));
    }

    #[test]
    fn empty_candidates_is_not_found() {
        let err = select(&[]).expect_err("no candidate");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }

    #[test]
    fn no_bitrate_candidates_is_not_found() {
        let list = [q("unknown", None)];
        assert!(select(&list).is_err());
    }

    #[test]
    fn zero_floor_means_original() {
        let c = q("m4a", None);
        assert!(meets_floor(&c, Some(0)));
        assert!(meets_floor(&c, None));
        assert!(!meets_floor(&c, Some(128)));
    }

    #[test]
    fn nonzero_floor_compares_actual() {
        let c = q("m4a", Some(128));
        assert!(meets_floor(&c, Some(128)));
        assert!(!meets_floor(&c, Some(320)));
    }
}

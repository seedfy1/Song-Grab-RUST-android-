//! BestQualityPolicy：QualityPolicy 端口的生产实现——只消费上游给的候选档位。
//! 不复制档位阶梯、不 spawn 外部进程；空候选登记为 NotFound。

use crate::l0::dto::QualityDto;
use crate::l0::error::{AppError, ErrorCode};
use crate::l2::traits::QualityPolicy;

/// 档位选择实现：取有码率候选中的最高码率。
pub struct BestQualityPolicy;

impl QualityPolicy for BestQualityPolicy {
    fn select(&self, candidates: &[QualityDto]) -> Result<QualityDto, AppError> {
        candidates
            .iter()
            .filter(|q| q.bitrate.is_some())
            .max_by_key(|q| q.bitrate.unwrap_or(0))
            .cloned()
            .ok_or_else(|| AppError::new(ErrorCode::NotFound, "无可用档位候选"))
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
    fn selects_highest_bitrate() {
        let list = [q("m4a", Some(128)), q("flac", Some(320))];
        let picked = BestQualityPolicy.select(&list).expect("ok");
        assert_eq!(picked.format, "flac");
    }

    #[test]
    fn empty_candidates_is_not_found() {
        let err = BestQualityPolicy.select(&[]).expect_err("err");
        assert_eq!(err.code(), ErrorCode::NotFound);
    }
}

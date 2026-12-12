use std::{error::Error, fs, iter::zip};
use itertools::Itertools;
use tempfile::TempDir;
use plotpy::{Barplot, Legend, Plot};
use vanille_models::report::ReportEntry;
use caramel::ns::format::prettify_name;

use crate::grouping::successful_recruits_sender::group_data;
use crate::colors::CATEGORY_COLORS;
use crate::labels::CATEGORY_LABELS;

pub async fn generate_successful_recruits_sender_plot(
    region: &str,
    entries: &[ReportEntry]
) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
    let (values, x_labels) = group_data(entries);

    let tmp_dir = TempDir::new()?;
    let output_path = tmp_dir.path().join("graph.png");

    let mut bar = Barplot::new();
    let mut bottom = vec![0.0; x_labels.len()];
    let x_labels_ref = x_labels.iter().map(|s| s.as_str()).collect_vec();
    for (index, (label, col)) in zip(CATEGORY_LABELS, CATEGORY_COLORS).enumerate() {
        let vals = &values[index];
        bar.set_label(
            label
        ).set_colors(
            &[col]
        ).set_bottom(
            &bottom
        ).draw_with_str(
            &x_labels_ref, vals
        );

        for i in 0..x_labels.len() {
            bottom[i] += vals[i] as f64;
        }
    }

    let mut legend = Legend::new();
    legend.set_location("best");
    legend.draw();

    Plot::new().add(&bar).add(&legend).set_figure_size_inches(
        16f64, 9f64
    ).grid_labels_legend(
        "Sender", "Nations Recruited"
    ).set_title(
        &format!("Successful Recruits by Sender ({})", prettify_name(region))
    ).set_rotation_ticks_x(45f64).extra(
        "plt.setp(plt.gca().get_xticklabels(), ha=\"right\")"
    ).set_save_tight(true).save(&output_path)?;

    Ok(fs::read(output_path)?)
}
